"use strict";
const vscode = require("vscode");
const languageclient = require("vscode-languageclient");
const { execFile } = require("node:child_process");
const path = require("node:path");
const { arch, platform } = require("node:process");
const { promisify } = require("node:util");
const { resolveExecutable, resolveLanguageServer } = require("./executable");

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

  function lspSettings() {
    const executablePath = selection.executablePath ?? null;
    return { egglog: { executablePath, enableDesugar: Boolean(executablePath) } };
  }

  function publishSelection() {
    // Deliver the latest state in order without tying CLI commands to LSP startup.
    notifications = notifications.then(async () => {
      if (client.isRunning()) {
        await client.sendNotification("workspace/didChangeConfiguration", {
          settings: lspSettings(),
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
          next = { restricted: true };
          break;
        }
        const value = configuredExecutable();
        const result = await resolveExecutable(value);
        if (vscode.workspace.isTrusted
            && value === configuredExecutable()) {
          next = { value, ...result };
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

  function reportServerError(detail, action, showReleases = false) {
    const host = `${platform}-${arch}`;
    output.appendLine(`Egglog language server on ${host}: ${detail}`);
    const showOutput = "Show Output";
    const releases = "GitHub Releases";
    const actions = showReleases ? [showOutput, releases] : [showOutput];
    void vscode.window.showErrorMessage(
      `The Egglog language server could not start on ${host}. ${action}`, ...actions,
    ).then((choice) => {
      if (choice === showOutput) output.show();
      if (choice === releases) {
        return vscode.env.openExternal(vscode.Uri.parse(
          "https://github.com/egraphs-good/egglog-language-server/releases/latest",
        ));
      }
    });
  }

  await refreshSelection();
  const reinstall = "Reinstall the Egglog extension or try the source VSIX from GitHub Releases.";
  const serverOptions = await resolveLanguageServer(context.extensionPath);
  if (serverOptions.error) {
    reportServerError(serverOptions.error, reinstall, true);
  } else {
    if (!vscode.workspace.isTrusted) {
      // Cargo loads configuration from its working directory and its parents.
      serverOptions.options = { cwd: context.extensionPath };
    }

    const onStartError = (error) => {
      const { command, args = [] } = serverOptions;
      const launch = [command, ...args].join(" ");
      const action = command === "cargo"
        ? "Check that stable Rust and Cargo are available on this editor host."
        : reinstall;
      reportServerError(`Could not start ${launch}. ${error?.message ?? error}`, action, command !== "cargo");
    };
    try {
      client = new languageclient.LanguageClient("egglog", serverOptions, {
        documentSelector: [{ scheme: "file", language: "egglog" }],
        outputChannel: output,
        initializationOptions: lspSettings,
      });
      context.subscriptions.push(client.onDidChangeState(() => {
        if (client.isRunning()) publishSelection();
      }));
      void client.start().catch(onStartError);
    } catch (error) {
      onStartError(error);
    }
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
    if (!file) return;
    let current;
    try {
      current = await refreshSelection();
    } catch (error) {
      vscode.window.showErrorMessage(`Could not update Egglog CLI. ${error.message}`);
      return;
    }
    if (current.restricted || !vscode.workspace.isTrusted) return;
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
