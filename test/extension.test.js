"use strict";
const assert = require("node:assert/strict");
const fs = require("node:fs");
const { createRequire } = require("node:module");
const os = require("node:os");
const path = require("node:path");
const vm = require("node:vm");
const { test } = require("node:test");
const { setImmediate: tick } = require("node:timers/promises");
const executable = require("../executable");

const extensionFile = require.resolve("../extension");
const source = fs.readFileSync(extensionFile, "utf8");
const requireFromExtension = createRequire(extensionFile);

function loadExtension(vscode, LanguageClient, modules = {}) {
  const module = { exports: {} };
  vm.runInNewContext(source, {
    module,
    require: (name) => {
      if (name === "vscode") return vscode;
      if (name === "vscode-languageclient") return { LanguageClient };
      return modules[name] ?? requireFromExtension(name);
    },
  });
  return module.exports;
}

test("trust, config and CLI commands keep one effective executable", { timeout: 5000 }, async (t) => {
  const extensionPath = fs.mkdtempSync(path.join(os.tmpdir(), "egglog source "));
  t.after(() => fs.rmSync(extensionPath, { recursive: true, force: true }));
  const manifest = path.join(extensionPath, "Cargo.toml");
  fs.writeFileSync(manifest, "");
  const handlers = new Map();
  const lookups = [];
  const updates = [];
  const tasks = [];
  const execs = [];
  const errors = [];
  const settings = [];
  const doc = {
    fileName: "/tmp/a # file.egg", languageId: "egglog",
    uri: { scheme: "file", fsPath: "/tmp/a # file.egg" },
    save: async () => true,
  };
  let listener;
  let grant;
  let activeEditorListener;
  let initializationOptions;
  let startOptions;
  let value = "";
  let auto = "/bin/egglog-experimental";
  let running = false;
  let finishStart;
  let onServerState;
  let rejectUpdate = false;
  let statusVisible = false;
  const status = {
    show() { statusVisible = true; },
    hide() { statusVisible = false; },
  };
  const workspace = {
    isTrusted: false,
    getConfiguration: () => ({ get: () => structuredClone(value) }),
    onDidChangeConfiguration: (callback) => { listener = callback; },
    onDidGrantWorkspaceTrust: (callback) => { grant = callback; },
    openTextDocument: async () => ({}),
  };
  const vscode = {
    workspace,
    window: {
      activeTextEditor: { document: doc },
      createOutputChannel: () => ({ appendLine() {} }),
      createStatusBarItem: () => status,
      onDidChangeActiveTextEditor: (callback) => { activeEditorListener = callback; },
      showInformationMessage: () => {},
      showErrorMessage: async (message) => { errors.push(message); return "Open Settings"; },
      showTextDocument: async () => {},
    },
    commands: {
      registerCommand: (command, callback) => handlers.set(command, callback),
      executeCommand: async (...args) => settings.push(args),
    },
    StatusBarAlignment: { Right: 1 },
    TaskScope: { Workspace: 1 },
    Uri: { file: (file) => ({ file }) },
    ProcessExecution: class {
      constructor(executable, args) { this.executable = executable; this.args = Array.from(args); }
    },
    Task: class {
      constructor(definition, _scope, _name, _source, execution) {
        this.definition = definition;
        this.execution = execution;
      }
    },
    tasks: { executeTask: async (task) => tasks.push(task) },
  };
  const extension = loadExtension(vscode, class {
    constructor(_name, server, client) {
      startOptions = server;
      initializationOptions = client.initializationOptions;
    }
    start() {
      return new Promise((resolve) => {
        finishStart = () => {
          running = true;
          onServerState();
          resolve();
        };
      });
    }
    onDidChangeState(callback) { onServerState = callback; }
    async stop() { running = false; }
    isRunning() { return running; }
    async sendNotification(method, params) {
      assert.equal(method, "workspace/didChangeConfiguration");
      if (rejectUpdate) throw new Error("Connection closed");
      updates.push(params.settings.egglog);
    }
  }, {
    "./executable": {
      ...executable,
      resolveExecutable: async (config) => {
        lookups.push(config);
        if (config === null) return { error: "Invalid executable setting" };
        return config === "missing" || (config === "" && !auto)
          ? { error: `Could not find ${config || "either binary"}` }
          : { executablePath: config || auto };
      },
    },
    "node:child_process": { execFile: (file, args, callback) => {
      execs.push([file, Array.from(args)]);
      callback(null);
    } },
  });
  const assertState = (state, executablePath) => {
    assert.equal(state.executablePath, executablePath);
    assert.equal(state.enableDesugar, Boolean(executablePath));
  };
  const onConfig = () => listener({ affectsConfiguration: (setting) =>
    setting === "egglog.executablePath" });
  await extension.activate({ subscriptions: [], extensionPath });
  assert.equal(startOptions.command, "cargo");
  assert.deepEqual(startOptions.args, ["+stable", "run", "--release", "--manifest-path", manifest]);
  assert.equal(startOptions.options.cwd, extensionPath);
  assertState(initializationOptions().egglog, null);
  assert.equal(status.text, "$(shield) egglog (Restricted)");
  await handlers.get("egglog.egglog_run")();
  assert.equal(tasks.length, 0);
  assert.deepEqual(lookups, []);

  workspace.isTrusted = true;
  grant();
  onConfig();
  await tick();
  assert.deepEqual(updates, []);
  assert.equal(status.text, "egglog-experimental");
  assert.equal(status.tooltip, auto);
  assertState(initializationOptions().egglog, auto);
  await handlers.get("egglog.egglog_run")();
  assert.equal(tasks[0].execution.executable, auto);
  finishStart();
  await tick();
  assertState(updates.at(-1), auto);

  value = "missing";
  onConfig();
  await tick();
  assertState(updates.at(-1), null);
  assert.equal(status.text, "$(warning) egglog: missing not found");
  assert.deepEqual(errors, []);
  await handlers.get("egglog.egglog_desugar")();
  assert.equal(tasks.length, 1);
  assert.equal(errors.length, 1);
  assert.deepEqual(settings[0], ["workbench.action.openSettings", "egglog.executablePath"]);

  value = { malformed: "egglog" };
  onConfig();
  await tick();
  assertState(updates.at(-1), null);
  assert.equal(status.text, "$(warning) egglog: invalid setting");
  assert.equal(status.tooltip, "Invalid executable setting");

  value = "/custom bin/egglog";
  onConfig();
  await tick();
  assertState(updates.at(-1), value);
  await handlers.get("egglog.egglog_desugar")();
  assert.equal(tasks[1].execution.executable, value);
  await handlers.get("egglog.egglog_dot_preview")();
  assert.deepEqual(execs[0], [value, ["--to-dot", doc.fileName]]);
  assertState(updates.at(-1), value);
  assert.equal(status.text, "egglog");

  value = "";
  auto = null;
  onConfig();
  await tick();
  assertState(updates.at(-1), null);
  assert.equal(status.text, "$(warning) egglog not found");
  auto = "/after install/egglog";
  rejectUpdate = true;
  await handlers.get("egglog.egglog_run")();
  await tick();
  assert.equal(tasks.at(-1).execution.executable, auto);
  rejectUpdate = false;
  onConfig();
  await tick();
  assertState(updates.at(-1), auto);
  assert.equal(status.command.command, "workbench.action.openSettings");
  assert.equal(statusVisible, true);
  vscode.window.activeTextEditor = { document: { ...doc, fileName: "/tmp/other.txt" } };
  activeEditorListener();
  assert.equal(statusVisible, false);
  await extension.deactivate();
  assert.equal(running, false);
});

test("a native-only install reports missing binaries and launch failures", async (t) => {
  const extensionPath = fs.mkdtempSync(path.join(os.tmpdir(), "egglog installed "));
  t.after(() => fs.rmSync(extensionPath, { recursive: true, force: true }));
  const command = path.join(extensionPath, "server",
    process.platform === "win32" ? "egglog-language-server.exe" : "egglog-language-server");
  const launches = [];
  const lines = [];
  const messages = [];
  let outputShown = 0;
  let releaseUrl;
  const vscode = {
    window: {
      createOutputChannel: () => ({
        appendLine: (line) => lines.push(line),
        show: () => { outputShown++; },
      }),
      createStatusBarItem: () => ({ hide() {} }),
      showErrorMessage: async (message, ...actions) => {
        messages.push(message);
        return actions[messages.length === 1 ? 0 : 1];
      },
      onDidChangeActiveTextEditor() {},
    },
    workspace: { isTrusted: false, onDidGrantWorkspaceTrust() {}, onDidChangeConfiguration() {} },
    commands: { registerCommand() {} },
    env: { openExternal: async (url) => { releaseUrl = url; } },
    Uri: { parse: (url) => url },
    StatusBarAlignment: { Right: 1 },
  };
  class LanguageClient {
    constructor(_name, serverOptions) { launches.push(serverOptions.command); }
    onDidChangeState() {}
    start() { return Promise.reject("Could not execute binary"); }
  }

  await loadExtension(vscode, LanguageClient).activate({ subscriptions: [], extensionPath });
  assert.deepEqual(launches, []);
  assert.ok(lines.at(-1).includes(command));
  assert.match(lines.at(-1), /missing or cannot run/);

  fs.mkdirSync(path.dirname(command));
  fs.writeFileSync(command, "", { mode: 0o755 });
  await loadExtension(vscode, LanguageClient).activate({ subscriptions: [], extensionPath });
  await tick();
  assert.deepEqual(launches, [command]);
  assert.ok(lines.at(-1).includes(command));
  assert.match(lines.at(-1), /Could not execute binary/);
  assert.equal(messages.length, 2);
  for (const message of messages) {
    assert.ok(message.includes(`${process.platform}-${process.arch}`));
    assert.match(message, /source VSIX from GitHub Releases/);
  }
  assert.equal(outputShown, 1);
  assert.equal(releaseUrl, "https://github.com/egraphs-good/egglog-language-server/releases/latest");
});
