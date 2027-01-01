// What the extension knows about the doom command. Nothing here needs VS Code, so it can be tried with node.
"use strict";

const { execFile } = require("child_process");
const fs = require("fs");
const os = require("os");
const path = require("path");

const DOCS = "https://github.com/doom-lang/doom/blob/main/docs/";
const LIMITS = { timeout: 60_000, maxBuffer: 32 * 1024 * 1024, windowsHide: true };

/**
 * The whole path of the program, or null. A bare name is looked up on the PATH only: Windows would also take a
 * doom.exe that lies in the folder of the project.
 */
function find(command, env = process.env) {
  const endings = process.platform === "win32" ? ["", ".exe"] : [""];
  const usable = (file) => {
    try {
      if (!fs.statSync(file).isFile()) return false;
      fs.accessSync(file, fs.constants.X_OK);
      return process.platform !== "win32" || /\.exe$/i.test(file);
    } catch {
      return false;
    }
  };
  const bare = !/[\\/]/.test(command);
  if (!bare && !path.isAbsolute(command)) return null;
  const key = Object.keys(env).find((name) => name.toUpperCase() === "PATH");
  const folders = bare ? (env[key] || "").split(path.delimiter).filter((folder) => path.isAbsolute(folder)) : [""];
  for (const folder of folders) {
    for (const ending of endings) {
      const file = path.join(folder, command + ending);
      if (usable(file)) return file;
    }
  }
  return null;
}

/** Runs the command without a shell. Never throws: `code` is null if it could not start or took too long. */
function run(program, args, cwd) {
  return new Promise((resolve) => {
    execFile(program, args, { ...LIMITS, cwd }, (error, stdout, stderr) => {
      const code = error ? (typeof error.code === "number" ? error.code : null) : 0;
      resolve({ code, stdout, stderr, why: code === null ? (error.killed ? "it took too long" : error.message) : "" });
    });
  });
}

/** Calls `work` with the path of a new folder and removes it afterwards. */
async function inTemporaryFolder(work) {
  const folder = await fs.promises.mkdtemp(path.join(os.tmpdir(), "doom-vscode-"));
  try {
    return await work(folder);
  } finally {
    await fs.promises.rm(folder, { recursive: true, force: true }).catch(() => {});
  }
}

/** The nearest folder at or above `file` with a Doomfile, or null. The doom command looks for it in the same way. */
function packageOf(file) {
  for (let folder = path.dirname(file); ; folder = path.dirname(folder)) {
    if (fs.existsSync(path.join(folder, "Doomfile"))) return folder;
    if (folder === path.dirname(folder)) return null;
  }
}

const isTest = (file) => file.endsWith("_test.doom");

/** What to give to the command for `file`: the folder to work in, and the source, or none for the whole package. */
function target(file) {
  const home = packageOf(file);
  const whole = home !== null && !isTest(file);
  return { cwd: home || path.dirname(file), source: whole ? [] : [file], whole };
}

const same = (a, b) => (process.platform === "win32" ? a.toLowerCase() === b.toLowerCase() : a === b);

/**
 * Checks `file`, or its package, and gives { problems, repairs, failed }. Each problem has the absolute path of its
 * file, or null if it belongs to no file.
 */
async function check(program, file, canCheck) {
  const { cwd, source, whole } = target(file);
  const result = await inTemporaryFolder((folder) => {
    const args = canCheck ? ["check", "--json"] : ["build", "--json", "-o", path.join(folder, "checked.doomed")];
    return run(program, [...args, ...source], cwd);
  });
  let report;
  try {
    report = JSON.parse(result.stdout);
  } catch {
    return { problems: [], repairs: [], failed: result.why || result.stderr.trim() || "the doom command gave no answer" };
  }
  const place = (found) => ({ ...found, file: found.file ? path.resolve(cwd, found.file) : null });
  const all = (report.findings || []).map(place);
  // A module or a file with tests is no program: it has no main, and the routes and capabilities of what it imports
  // only make sense in the program they belong to. So only its own lines count.
  const missing = (found) => found.code === "B004" && /no 'main' function/.test(found.message);
  const own = (found) => !found.file || same(found.file, path.resolve(file));
  const part = !whole && all.some(missing);
  const problems = part ? all.filter((found) => own(found) && !missing(found)) : all;
  return { problems, repairs: (report.hardened || []).map(place), failed: "" };
}

/** Whether this version of the command has `doom check`. */
async function hasCheck(program) {
  return (await run(program, ["check", "--help"], os.tmpdir())).code === 0;
}

/** Whether it has `doom lsp`. */
async function hasServer(program) {
  return (await run(program, ["lsp", "--help"], os.tmpdir())).code === 0;
}

/** The text in the usual layout, or null if it has a syntax error, which the check reports. */
function format(program, text) {
  return inTemporaryFolder(async (folder) => {
    const file = path.join(folder, "source.doom");
    await fs.promises.writeFile(file, text, "utf8");
    const result = await run(program, ["fmt", file], folder);
    return result.code === 0 ? fs.promises.readFile(file, "utf8") : null;
  });
}

const help = (code) => `${DOCS}errors.md#${code.toLowerCase()}`;

module.exports = { DOCS, check, find, format, hasCheck, hasServer, help, isTest, run, target };
