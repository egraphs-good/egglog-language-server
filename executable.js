"use strict";

const path = require("node:path");
const { constants } = require("node:fs");
const fs = require("node:fs/promises");

async function isExecutable(file, windows) {
  try {
    if (!(await fs.stat(file)).isFile()) return false;
    if (!windows) await fs.access(file, constants.X_OK);
    return true;
  } catch {
    return false;
  }
}

async function resolveExecutable(value, {
  platform = process.platform,
  searchPath = process.env.PATH || "",
  checkExecutable = isExecutable,
} = {}) {
  if (typeof value !== "string") {
    return { error: "Set egglog.executablePath to an executable name, an absolute path, or an empty string for Auto." };
  }
  const windows = platform === "win32";
  const paths = windows ? path.win32 : path.posix;
  const isAbsolute = (file) =>
    paths.isAbsolute(file) && (!windows || paths.parse(file).root.length > 1);
  const explicit = value !== "";
  const windowsHint = windows ? " On Windows, use a native .exe file." : "";
  if (explicit && windows && /\.(cmd|bat)$/i.test(value)) {
    return { error: `Egglog cannot run the batch wrapper "${value}".${windowsHint}` };
  }

  if (explicit && isAbsolute(value)) {
    if ((!windows || /\.exe$/i.test(value)) && await checkExecutable(value, windows)) {
      return { executablePath: value };
    }
    return { error: `Egglog executable "${value}" is unavailable or cannot run.${windowsHint}` };
  }

  if (explicit && (/[\\/]/.test(value) || value.startsWith("~") || /^[A-Za-z]:/.test(value)
      || value === "." || value === "..")) {
    return { error: `Use an executable name on PATH or an absolute path instead of "${value}". `
      + `For example, set egglog.executablePath to "${windows ? "C:\\Tools\\egglog.exe" : "/opt/bin/egglog"}".` };
  }

  const directories = searchPath.split(paths.delimiter).filter(isAbsolute);
  const names = explicit ? [value] : ["egglog-experimental", "egglog"];
  for (const name of names) {
    const filename = windows && !/\.exe$/i.test(name) ? `${name}.exe` : name;
    for (const directory of directories) {
      const file = paths.join(directory, filename);
      if (await checkExecutable(file, windows)) return { executablePath: file };
    }
  }

  return { error: explicit
    ? `Could not find Egglog executable "${value}" on this host's PATH.${windowsHint}`
    : `Could not find egglog-experimental or egglog on this host's PATH.${windowsHint}` };
}

async function resolveLanguageServer(extensionPath, {
  platform = process.platform,
  checkExecutable = isExecutable,
} = {}) {
  const windows = platform === "win32";
  const paths = windows ? path.win32 : path.posix;
  const command = paths.join(extensionPath, "server",
    windows ? "egglog-language-server.exe" : "egglog-language-server");
  if (await checkExecutable(command, windows)) return { command };

  const manifest = paths.join(extensionPath, "Cargo.toml");
  const source = await fs.stat(manifest).catch(() => null);
  if (source?.isFile()) {
    return { command: "cargo", args: ["+stable", "run", "--release", "--manifest-path", manifest] };
  }

  return { error: `Bundled Egglog language server "${command}" is missing or cannot run. `
    + `Source manifest "${manifest}" is unavailable.` };
}

module.exports = { resolveExecutable, resolveLanguageServer };
