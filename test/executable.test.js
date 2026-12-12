"use strict";
const assert = require("node:assert/strict");
const fs = require("node:fs/promises");
const os = require("node:os");
const path = require("node:path");
const { test } = require("node:test");
const { resolveExecutable, resolveLanguageServer } = require("../executable");

test("Auto checks experimental before core, even in a later PATH directory", async (t) => {
  if (process.platform === "win32") return t.skip("POSIX executable permissions");
  const root = await fs.mkdtemp(path.join(os.tmpdir(), "egglog tools "));
  t.after(() => fs.rm(root, { recursive: true, force: true }));
  const first = path.join(root, "first");
  const second = path.join(root, "second");
  await fs.mkdir(first);
  await fs.mkdir(second);
  const core = path.join(first, "egglog");
  const experimental = path.join(second, "egglog-experimental");
  await fs.writeFile(core, "", { mode: 0o755 });
  await fs.writeFile(experimental, "", { mode: 0o755 });
  const options = { searchPath: [first, second].join(path.delimiter) };

  assert.deepEqual(await resolveExecutable("", options), { executablePath: experimental });
  assert.deepEqual(await resolveExecutable("egglog", options), { executablePath: core });
  assert.deepEqual(await resolveExecutable(experimental, options), { executablePath: experimental });
  await fs.chmod(experimental, 0o644);
  assert.deepEqual(await resolveExecutable("", options), { executablePath: core });
  await fs.chmod(experimental, 0o755);
  await fs.unlink(core);
  assert.deepEqual(await resolveExecutable("", options), { executablePath: experimental });
  assert.match((await resolveExecutable("egglog", options)).error, /Could not find.*"egglog"/);
  await fs.unlink(experimental);
  assert.match((await resolveExecutable("", options)).error, /egglog-experimental or egglog/);
});

test("skips relative/empty PATH entries and rejects relative settings", async () => {
  const seen = [];
  const options = {
    platform: "linux",
    searchPath: ".:relative::/valid",
    checkExecutable: async (file) => {
      seen.push(file);
      return false;
    },
  };
  assert.ok((await resolveExecutable("", options)).error);
  assert.deepEqual(seen, ["/valid/egglog-experimental", "/valid/egglog"]);
  for (const value of ["./egglog", "~/tools/egglog", "other/egglog"]) {
    assert.match((await resolveExecutable(value, options)).error, /absolute path/);
  }
  assert.equal(seen.length, 2);
});

test("Windows accepts absolute native executables and skips batch wrappers", async () => {
  const native = path.win32.join("C:\\Tools with spaces", "egglog.exe");
  const seen = [];
  const options = {
    platform: "win32",
    searchPath: ".;\\rooted;C:relative;;C:\\Tools with spaces",
    checkExecutable: async (file) => {
      seen.push(file);
      return file === native;
    },
  };
  assert.deepEqual(await resolveExecutable("", options), { executablePath: native });
  assert.deepEqual(seen, ["C:\\Tools with spaces\\egglog-experimental.exe", native]);
  assert.deepEqual(await resolveExecutable(native, options), { executablePath: native });
  assert.match((await resolveExecutable("compiler.cmd", options)).error, /batch wrapper.*\.exe/);
  assert.match((await resolveExecutable("C:\\Tools\\compiler.bat", options)).error, /batch wrapper/);
  for (const relative of ["C:egglog", "\\egglog", ".\\egglog"]) {
    assert.match((await resolveExecutable(relative, options)).error, /absolute path/);
  }
});

test("resolves the bundled language server on Windows and Unix", async () => {
  for (const [platform, extensionPath, command] of [
    ["win32", "C:\\Extensions with spaces\\egglog",
      "C:\\Extensions with spaces\\egglog\\server\\egglog-language-server.exe"],
    ["linux", "/extensions with spaces/egglog",
      "/extensions with spaces/egglog/server/egglog-language-server"],
  ]) {
    const checkExecutable = async (file, windows) => {
      assert.equal(file, command);
      assert.equal(windows, platform === "win32");
      return true;
    };
    assert.deepEqual(await resolveLanguageServer(extensionPath, { platform, checkExecutable }),
      { command });
  }
});
