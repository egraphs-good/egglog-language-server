"use strict";
const vscode = require("vscode");
const languageclient = require("vscode-languageclient");
const { execFile } = require("node:child_process");
const path = require("node:path");
const { promisify } = require("node:util");
const { resolveExecutable } = require("./executable");

const execFileAsync = promisify(execFile);
const executableSetting = "egglog.executablePath";
const settingsCommand = "workbench.action.openSettings";
const openSettings = "Open Settings";

let client;

async function savedEgglogPath() {
  if (!vscode.workspace.isTrusted) {
    vscode.window.showInformationMessage("Egglog commands require a trusted workspace.");
    return;
  }

  const document = vscode.window.activeTextEditor?.document;
  if (document?.languageId !== "egglog" || document.uri.scheme !== "file") {
    vscode.window.showInformationMessage("Open a saved Egglog file to run this command.");
    return;
  }

  try {
    if (await document.save()) {
      return document.uri.fsPath;
    }
    vscode.window.showErrorMessage("The Egglog file could not be saved.");
  } catch (error) {
    vscode.window.showErrorMessage(`The Egglog file could not be saved. ${error.message}`);
  }
}

async function activate(context) {
  const output = vscode.window.createOutputChannel("Egglog");
  const status = vscode.window.createStatusBarItem(vscode.StatusBarAlignment.Right);
  status.name = "Egglog executable";
  status.command = { command: settingsCommand, title: openSettings, arguments: [executableSetting] };
  context.subscriptions.push(output, status);

  let selection;
  let queue = Promise.resolve();
  let notifications = Promise.resolve();

  function configuredExecutable() {
    const value = vscode.workspace.getConfiguration("egglog").get("executablePath", "");
    return typeof value === "string" ? value : null;
  }

  function renderStatus() {
    const document = vscode.window.activeTextEditor?.document;
    if (!selection || document?.languageId !== "egglog"
        || path.extname(document.fileName).toLowerCase() !== ".egg") {
      status.hide();
      return;
    }
    if (selection.restricted) {
      status.text = "$(shield) egglog (Restricted)";
      status.tooltip = "Egglog execution requires a trusted workspace.";
    } else if (selection.executablePath) {
      status.text = path.basename(selection.executablePath);
      status.tooltip = selection.executablePath;
    } else {
      if (selection.value === null) {
        status.text = "$(warning) egglog: invalid setting";
      } else {
        status.text = selection.value
          ? `$(warning) egglog: ${selection.value} not found`
          : "$(warning) egglog not found";
      }
      status.tooltip = selection.error;
    }
    status.show();
  }

  function publishSelection() {
    // Deliver the latest state in order without tying CLI commands to LSP startup.
    notifications = notifications.then(async () => {
      if (client.isRunning()) {
        await client.sendNotification("workspace/didChangeConfiguration", {
          settings: { egglog: selection.state },
        });
      }
    }).catch((error) => output.appendLine(`Could not update Egglog language server: ${error.message}`));
  }

  function refreshSelection() {
    const refresh = queue.then(async () => {
      let next;
      // Settings and trust can change while the filesystem lookup is in flight.
      for (;;) {
        if (!vscode.workspace.isTrusted) {
          next = { restricted: true, state: { executablePath: null, enableDesugar: false } };
          break;
        }
        const value = configuredExecutable();
        const result = await resolveExecutable(value);
        if (vscode.workspace.isTrusted
            && value === configuredExecutable()) {
          next = { value, ...result, state: {
            executablePath: result.executablePath ?? null,
            enableDesugar: Boolean(result.executablePath),
          } };
          break;
        }
      }

      if (JSON.stringify(next) !== JSON.stringify(selection)) {
        const mode = next.restricted ? "Restricted" : next.value === "" ? "Auto" : "explicit";
        output.appendLine(`Egglog CLI (${mode}): ${next.executablePath ?? next.error ?? "disabled"}`);
      }
      selection = next;
      renderStatus();
      if (client?.isRunning()) publishSelection();
      return next;
    });
    queue = refresh.catch((error) => output.appendLine(`Could not update Egglog CLI: ${error.message}`));
    return refresh;
  }

  await refreshSelection();
  const serverOptions = {
    command: "cargo",
    args: [
      "+stable", "run", "--release", "--manifest-path",
      path.join(context.extensionPath, "Cargo.toml"),
    ],
  };
  if (!vscode.workspace.isTrusted) {
    // Cargo loads configuration from its working directory and its parents.
    serverOptions.options = { cwd: context.extensionPath };
  }

  try {
    client = new languageclient.LanguageClient("egglog", serverOptions, {
      documentSelector: [{ scheme: "file", language: "egglog" }],
      outputChannel: output,
      initializationOptions: () => ({ egglog: selection.state }),
    });
    context.subscriptions.push(client.onDidChangeState(() => {
      if (client.isRunning()) publishSelection();
    }));
    void client.start().catch(() => {
      vscode.window.showErrorMessage("egglog-language-server couldn't be started.");
    });
  } catch {
    vscode.window.showErrorMessage("egglog-language-server couldn't be started.");
  }

  context.subscriptions.push(
    vscode.window.onDidChangeActiveTextEditor(renderStatus),
    vscode.workspace.onDidChangeConfiguration((event) => {
      if (event.affectsConfiguration(executableSetting)) {
        void refreshSelection().catch(() => {});
      }
    }),
    vscode.workspace.onDidGrantWorkspaceTrust(() => {
      void refreshSelection().catch(() => {});
    })
  );

  async function withExecutable(run) {
    const file = await savedEgglogPath();
    if (!file || !vscode.workspace.isTrusted) return;
    let current;
    try {
      current = await refreshSelection();
    } catch (error) {
      vscode.window.showErrorMessage(`Could not update Egglog CLI. ${error.message}`);
      return;
    }
    if (!current || current.restricted || !vscode.workspace.isTrusted) return;
    if (!current.executablePath) {
      if (await vscode.window.showErrorMessage(current.error, openSettings) === openSettings) {
        await vscode.commands.executeCommand(settingsCommand, executableSetting);
      }
      return;
    }
    await run(current.executablePath, file);
  }

  async function executeEgglogTask(name, args, executablePath, file) {
    const execution = new vscode.ProcessExecution(executablePath, [...args, file]);
    const task = new vscode.Task(
      { type: "process" },
      vscode.TaskScope.Workspace,
      name,
      "egglog",
      execution
    );
    // https://github.com/microsoft/vscode/issues/157756
    task.definition.command = executablePath;

    try {
      await vscode.tasks.executeTask(task);
    } catch (error) {
      vscode.window.showErrorMessage(`Could not start the Egglog task. ${error.message}`);
    }
  }

  context.subscriptions.push(
    vscode.commands.registerCommand("egglog.egglog_run", () =>
      withExecutable((executable, file) => executeEgglogTask("egglog", [], executable, file))
    ),
    vscode.commands.registerCommand("egglog.egglog_desugar", () =>
      withExecutable((executable, file) =>
        executeEgglogTask("egglog-desugar", ["--mode", "desugar"], executable, file))
    ),
    vscode.commands.registerCommand("egglog.egglog_dot_preview", () =>
      withExecutable(async (executable, file) => {
        try {
          await execFileAsync(executable, ["--to-dot", file]);
          const { dir, name } = path.parse(file);
          const dotFile = vscode.Uri.file(path.join(dir, `${name}.dot`));
          const document = await vscode.workspace.openTextDocument(dotFile);
          await vscode.window.showTextDocument(document, 1, false);
        } catch (error) {
          vscode.window.showErrorMessage(`Could not preview the Egglog dot file. ${error.message}`);
        }
      })
    )
  );
}

function deactivate() {
  if (client) return client.stop();
}

module.exports = { activate, deactivate };
