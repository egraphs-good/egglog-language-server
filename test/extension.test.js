"use strict";
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");
const { test } = require("node:test");
const { setImmediate: tick } = require("node:timers/promises");

test("trust, config and CLI commands keep one effective executable", { timeout: 5000 }, async () => {
  const source = fs.readFileSync(require.resolve("../extension"), "utf8");
  const handlers = new Map();
  const lookups = [];
  const updates = [];
  const tasks = [];
  const execs = [];
  const errors = [];
  const settings = [];
  const logs = [];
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
      createOutputChannel: () => ({ appendLine: (line) => logs.push(line) }),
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
  const module = { exports: {} };
  vm.runInNewContext(source, {
    module,
    require: (name) => {
      switch (name) {
        case "vscode": return vscode;
        case "vscode-languageclient": return { LanguageClient: class {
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
        } };
        case "./executable": return { resolveExecutable: async (config) => {
          lookups.push(config);
          if (config === null) return { error: "Invalid executable setting" };
          return config === "missing" || (config === "" && !auto)
            ? { error: `Could not find ${config || "either binary"}` }
            : { executablePath: config || auto };
        } };
        case "node:child_process": return { execFile: (file, args, callback) => {
          execs.push([file, Array.from(args)]);
          callback(null);
        } };
        default: return require(name);
      }
    },
  });
  const assertState = (state, executablePath) => {
    assert.equal(state.executablePath, executablePath);
    assert.equal(state.enableDesugar, Boolean(executablePath));
  };
  const onConfig = () => listener({ affectsConfiguration: (setting) =>
    setting === "egglog.executablePath" });
  await module.exports.activate({ subscriptions: [], extensionPath: "/extension" });
  assert.equal(startOptions.options.cwd, "/extension");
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
  assert.match(logs.at(-1), /Could not update Egglog language server: Connection closed/);
  rejectUpdate = false;
  onConfig();
  await tick();
  assertState(updates.at(-1), auto);
  assert.match(logs.findLast((line) => line.startsWith("Egglog CLI")), /Egglog CLI \(Auto\): \/after install\/egglog/);
  assert.equal(status.command.command, "workbench.action.openSettings");
  assert.equal(statusVisible, true);
  vscode.window.activeTextEditor = { document: { ...doc, fileName: "/tmp/other.txt" } };
  activeEditorListener();
  assert.equal(statusVisible, false);
  await module.exports.deactivate();
  assert.equal(running, false);
});
