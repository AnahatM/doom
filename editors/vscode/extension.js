"use strict";

const path = require("path");
const vscode = require("vscode");
const doom = require("./doom");
const { Server } = require("./server");

const setting = (name) => vscode.workspace.getConfiguration("doom").get(name);

let output, problems, repairs;
/** The program that was found, and whether it has `doom check`. Asked once for each value of doom.path. */
let command = null;
let complained = false;
/** `doom lsp`, if this version of the command has it. Then it finds the errors while somebody types. */
let server = null;
/** Which files the last check of a target marked, and the number of that check. */
const checks = new Map();

function activate(context) {
  output = vscode.window.createOutputChannel("Doom");
  problems = vscode.languages.createDiagnosticCollection("doom");
  repairs = vscode.languages.createDiagnosticCollection("doom-repairs");
  const on = (event, action) => event((value) => void Promise.resolve(action(value)).catch(report));
  const files = { language: "doom", scheme: "file" };
  context.subscriptions.push(
    vscode.workspace.onDidChangeTextDocument((change) => change.contentChanges.length && tell("didChange", change.document)),
    vscode.workspace.onDidCloseTextDocument((document) => tell("didClose", document)),
    vscode.languages.registerHoverProvider(files, { provideHover: hover }),
    vscode.languages.registerDefinitionProvider(files, { provideDefinition: definition }),
    vscode.languages.registerCodeActionsProvider(files, { provideCodeActions: fixes }, { providedCodeActionKinds: [vscode.CodeActionKind.QuickFix] }),
    vscode.languages.registerDocumentSymbolProvider(files, { provideDocumentSymbols: outline }),
    vscode.languages.registerCompletionItemProvider(files, { provideCompletionItems: complete }, "."),
    { dispose: stop },
    output,
    problems,
    repairs,
    on(vscode.workspace.onDidOpenTextDocument, opened),
    on(vscode.workspace.onDidSaveTextDocument, saved),
    on(vscode.workspace.onDidGrantWorkspaceTrust, checkAll),
    on(vscode.workspace.onDidChangeConfiguration, (change) => {
      if (!change.affectsConfiguration("doom")) return;
      command = null;
      complained = false;
      stop();
      problems.clear();
      repairs.clear();
      return checkAll();
    }),
    vscode.commands.registerCommand("doom.build", () => build().catch(report)),
    vscode.commands.registerCommand("doom.test", () => test().catch(report)),
    vscode.commands.registerCommand("doom.explain", explain),
    vscode.languages.registerDocumentFormattingEditProvider(files, { provideDocumentFormattingEdits: layout }),
  );
  void checkAll().catch(report);
}

function report(error) {
  output.appendLine(String((error && error.stack) || error));
}

/** The program, or null. Starts nothing in a folder that is not trusted. Says only once that it is missing. */
async function program(asked = false) {
  if (!vscode.workspace.isTrusted) return null;
  if (!command) {
    const found = doom.find(setting("path"));
    if (found) {
      const canCheck = await doom.hasCheck(found);
      command = { path: found, canCheck, canServe: canCheck && (await doom.hasServer(found)) };
    }
  }
  if (!command && (asked || !complained)) {
    complained = true;
    const [change, how] = ["Set the path", "How to build it"];
    const message = `The command '${setting("path")}' was not found. Put doom on the PATH, or set its whole path.`;
    // Not awaited, because the message stays until somebody answers it.
    vscode.window.showWarningMessage(message, change, how).then((answer) => {
      if (answer === change) return vscode.commands.executeCommand("workbench.action.openSettings", "doom.path");
      if (answer === how) return vscode.env.openExternal(vscode.Uri.parse(`${doom.DOCS}getting-started.md`));
    });
  }
  return command;
}

const isSource = (document) => document.languageId === "doom" && document.uri.scheme === "file";
const isRules = (document) => document.uri.scheme === "file" && path.basename(document.uri.fsPath) === "Doomfile";

/** Starts the server once, and tells it about the files that are open already. */
function serve(path) {
  if (server) return;
  const started = new Server(path, received, () => {
    if (server !== started) return;
    server = null;
    // Without it the errors come when a file is saved, as with an older command.
    if (command) command.canServe = false;
    report("doom lsp ended");
    void checkAll().catch(report);
  });
  server = started;
  vscode.workspace.textDocuments.filter(isSource).forEach((document) => tell("didOpen", document));
}

function stop() {
  const old = server;
  server = null;
  if (old) void old.stop();
}

/** Says what happened to a file. The whole text goes each time. */
function tell(what, document) {
  if (!server || !(isSource(document) || (isRules(document) && what === "didSave"))) return;
  const { version } = document;
  const uri = document.uri.toString();
  const text = what === "didOpen" || what === "didChange" ? document.getText() : undefined;
  const about = { textDocument: what === "didOpen" ? { uri, version, languageId: "doom", text } : { uri, version } };
  if (what === "didChange") about.contentChanges = [{ text }];
  const to = server;
  void to.ready.then((ready) => ready && to.tell(`textDocument/${what}`, about));
}

const range = (r) => new vscode.Range(r.start.line, r.start.character, r.end.line, r.end.character);

/** Errors and repairs for one file. */
function received(method, params) {
  if (method !== "textDocument/publishDiagnostics" || !setting("checkOnSave")) return;
  const uri = vscode.Uri.parse(params.uri);
  const [errors, notes] = [[], []];
  for (const d of params.diagnostics) {
    const repair = d.severity === 4;
    const mark = new vscode.Diagnostic(range(d.range), repair ? `Repaired: ${d.message}` : d.message, repair ? vscode.DiagnosticSeverity.Hint : vscode.DiagnosticSeverity.Error);
    mark.source = "doom";
    if (d.code) mark.code = { value: d.code, target: vscode.Uri.parse(doom.help(d.code)) };
    (repair ? notes : errors).push(mark);
  }
  problems.set(uri, errors);
  repairs.set(uri, setting("showRepairs") ? notes : []);
}

/** The answer of the server to a question about a place, or null without a server. */
async function ask(method, document, position, more = {}) {
  const to = server;
  if (!to || !(await to.ready)) return null;
  return to.request(`textDocument/${method}`, { textDocument: { uri: document.uri.toString() }, position, ...more });
}

/** The repairs that have one right answer, for the errors in these lines. */
async function fixes(document, { start, end }) {
  const place = ({ line, character }) => ({ line, character });
  const about = { range: { start: place(start), end: place(end) }, context: { diagnostics: [] } };
  return ((await ask("codeAction", document, undefined, about)) || []).map((offered) => {
    const action = new vscode.CodeAction(offered.title, vscode.CodeActionKind.QuickFix);
    action.edit = new vscode.WorkspaceEdit();
    action.isPreferred = true;
    for (const [uri, edits] of Object.entries(offered.edit.changes)) {
      for (const e of edits) action.edit.replace(vscode.Uri.parse(uri), range(e.range), e.newText);
    }
    return action;
  });
}

async function hover(document, position) {
  const answer = await ask("hover", document, position);
  // Not trusted, so that a comment in a file cannot hold a link that runs a command.
  return answer && new vscode.Hover(new vscode.MarkdownString(answer.contents.value), answer.range && range(answer.range));
}

async function definition(document, position) {
  const answer = await ask("definition", document, position);
  return answer && new vscode.Location(vscode.Uri.parse(answer.uri), range(answer.range));
}

async function outline(document) {
  // The numbers of the protocol begin at 1, and those of VS Code at 0.
  const one = (s) => {
    const symbol = new vscode.DocumentSymbol(s.name, s.detail || "", s.kind - 1, range(s.range), range(s.selectionRange));
    symbol.children = (s.children || []).map(one);
    return symbol;
  };
  return ((await ask("documentSymbol", document)) || []).map(one);
}

async function complete(document, position) {
  return ((await ask("completion", document, position)) || []).map((i) => {
    const item = new vscode.CompletionItem(i.label, i.kind - 1);
    item.detail = i.detail;
    item.documentation = i.documentation;
    item.range = range(i.textEdit.range);
    return item;
  });
}

async function opened(document) {
  if (!isSource(document)) return;
  const before = server;
  await check(document);
  // The start of the server told it about every open file.
  if (before) tell("didOpen", document);
}

function saved(document) {
  if (server) return tell("didSave", document);
  // The rules of a package decide whether its modules compile.
  return isRules(document) ? checkAll() : check(document);
}

function checkAll() {
  const once = new Map();
  for (const document of vscode.workspace.textDocuments.filter(isSource)) once.set(key(document.uri.fsPath), document);
  return Promise.all([...once.values()].map(check));
}

/** A package is checked as a whole, and any other file by itself. */
function key(file) {
  const { cwd, whole } = doom.target(file);
  return whole ? cwd : file;
}

async function check(document) {
  if (!isSource(document)) return;
  const found = await program();
  if (found?.canServe) return serve(found.path);
  if (!found || !setting("checkOnSave")) return;
  const file = document.uri.fsPath;
  const about = key(file);
  const number = (checks.get(about)?.number || 0) + 1;
  checks.set(about, { number, files: checks.get(about)?.files || [] });
  const result = await doom.check(found.path, file, found.canCheck);
  // A later check of the same program began in the meantime.
  if (checks.get(about).number !== number) return;
  if (result.failed) report(`${file}: ${result.failed}`);

  const errors = group(result.problems, file, (p) => {
    const text = p.fix ? `${p.message}\n\nFix: ${p.fix}` : p.message;
    const mark = new vscode.Diagnostic(line(p), text, vscode.DiagnosticSeverity.Error);
    if (p.code) mark.code = { value: p.code, target: vscode.Uri.parse(doom.help(p.code)) };
    return mark;
  });
  const notes = group(setting("showRepairs") ? result.repairs : [], file, (r) => new vscode.Diagnostic(line(r), `Repaired: ${r.message}`, vscode.DiagnosticSeverity.Hint));
  for (const old of checks.get(about).files) {
    problems.delete(vscode.Uri.file(old));
    repairs.delete(vscode.Uri.file(old));
  }
  for (const [name, marks] of errors) problems.set(vscode.Uri.file(name), marks);
  for (const [name, marks] of notes) repairs.set(vscode.Uri.file(name), marks);
  checks.set(about, { number, files: [...new Set([...errors.keys(), ...notes.keys()])] });
}

/** The marks for each file. A finding without a file, such as an unreadable one, goes to `fallback`. */
function group(found, fallback, mark) {
  const files = new Map();
  for (const one of found) {
    const name = one.file || fallback;
    const diagnostic = mark(one);
    diagnostic.source = "doom";
    files.set(name, [...(files.get(name) || []), diagnostic]);
  }
  return files;
}

/** The compiler names a line, so the whole line is marked, without the blanks before it if the file is open. */
function line(found) {
  const at = Math.max(0, (found.line || 1) - 1);
  const open = vscode.workspace.textDocuments.find((d) => found.file && d.uri.scheme === "file" && d.uri.fsPath.toLowerCase() === found.file.toLowerCase());
  if (!open || at >= open.lineCount) return new vscode.Range(at, 0, at, Number.MAX_SAFE_INTEGER);
  const text = open.lineAt(at);
  return new vscode.Range(at, text.firstNonWhitespaceCharacterIndex, at, text.range.end.character);
}

async function layout(document) {
  const found = await program();
  if (!found) return [];
  const before = document.getText();
  const after = await doom.format(found.path, before);
  // Whoever goes on typing meanwhile must not lose it.
  if (after === null || after === before || document.getText() !== before) return [];
  return [vscode.TextEdit.replace(new vscode.Range(document.positionAt(0), document.positionAt(before.length)), after)];
}

/** The saved file in front, or null with a message. */
async function current() {
  const document = vscode.window.activeTextEditor?.document;
  if (!document || !(isSource(document) || isRules(document))) {
    vscode.window.showInformationMessage("Open a .doom file or a Doomfile first.");
    return null;
  }
  return (await document.save()) ? document.uri.fsPath : null;
}

async function show(title, args, cwd) {
  const found = await program(true);
  if (!found) return;
  output.show(true);
  output.appendLine(`> doom ${args.join(" ")}`);
  const result = await vscode.window.withProgress({ location: vscode.ProgressLocation.Window, title }, () => doom.run(found.path, args, cwd));
  output.appendLine([result.stdout, result.stderr, result.why].filter(Boolean).join("\n").trimEnd());
  output.appendLine("");
  vscode.window.setStatusBarMessage(result.code === 0 ? `$(check) ${title}: done` : `$(error) ${title}: failed, see the Doom output`, 5000);
}

async function build() {
  const file = await current();
  if (!file) return;
  const { cwd, source } = doom.target(file);
  if (source.length && doom.isTest(file)) return test();
  await show("Doom build", ["build", ...source], cwd);
}

async function test() {
  const file = await current();
  if (!file) return;
  const { cwd } = doom.target(file);
  await show("Doom tests", ["test", ...(doom.isTest(file) ? [file] : [])], cwd);
}

async function explain() {
  const marked = vscode.window.activeTextEditor && problems.get(vscode.window.activeTextEditor.document.uri);
  const value = marked?.find((d) => d.range.contains(vscode.window.activeTextEditor.selection.active))?.code?.value || "";
  const code = await vscode.window.showInputBox({
    prompt: "Code of an error, such as B030",
    value,
    validateInput: (text) => (/^[BJR]\d{3}$/i.test(text.trim()) ? null : "A code is B, J or R with three digits."),
  });
  if (code) await vscode.env.openExternal(vscode.Uri.parse(doom.help(code.trim())));
}

module.exports = { activate, deactivate: stop };
