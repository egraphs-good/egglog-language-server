"use strict";
const vscode = require("vscode");
const languageclient = require("vscode-languageclient");
const { execFile } = require("node:child_process");
const path = require("node:path");
const { promisify } = require("node:util");

const execFileAsync = promisify(execFile);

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

async function executeEgglogTask(name, args) {
  const file = await savedEgglogPath();
  if (!file) return;

  const executablePath = vscode.workspace.getConfiguration("egglog").get("executablePath") || "egglog";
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

function activate(context) {
  try {
    const serverOptions = {
      command: "cargo",
      args: [
        "+stable",
        "run",
        "--release",
        "--manifest-path",
        context.extensionPath + "/Cargo.toml",
      ],
    };
    if (!vscode.workspace.isTrusted) {
      // Cargo loads configuration from its working directory and its parents.
      serverOptions.options = { cwd: context.extensionPath };
    }
    const clientOptions = {
      documentSelector: [
        {
          scheme: "file",
          language: "egglog",
        },
      ],
      initializationOptions: {
        executablePath: vscode.workspace.getConfiguration("egglog").get("executablePath") || "egglog",
        enableDesugar: vscode.workspace.isTrusted,
      },
    };
    client = new languageclient.LanguageClient(
      "egglog",
      serverOptions,
      clientOptions
    );
    client.start().catch(() => {
      vscode.window.showErrorMessage("egglog-language-server couldn't be started.");
    });
  } catch (e) {
    vscode.window.showErrorMessage(
      "egglog-language-server couldn't be started."
    );
  }

  context.subscriptions.push(
    vscode.commands.registerCommand("egglog.egglog_run", () =>
      executeEgglogTask("egglog", [])
    ),
    vscode.commands.registerCommand("egglog.egglog_desugar", () =>
      executeEgglogTask("egglog-desugar", ["--mode", "desugar"])
    ),
    vscode.commands.registerCommand(
      "egglog.egglog_dot_preview",
      async () => {
        const file = await savedEgglogPath();
        if (!file) return;

        const executablePath = vscode.workspace.getConfiguration("egglog").get("executablePath") || "egglog";
        try {
          await execFileAsync(executablePath, ["--to-dot", file]);
          const { dir, name } = path.parse(file);
          const dotFile = vscode.Uri.file(path.join(dir, `${name}.dot`));
          const document = await vscode.workspace.openTextDocument(dotFile);
          await vscode.window.showTextDocument(document, 1, false);
        } catch (error) {
          vscode.window.showErrorMessage(`Could not preview the Egglog dot file. ${error.message}`);
        }
      }
    )
  );
}

function deactivate() {
  if (client) return client.stop();
}

module.exports = { activate, deactivate };
