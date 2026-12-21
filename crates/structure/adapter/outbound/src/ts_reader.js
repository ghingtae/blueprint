const fs = require("fs");
const path = require("path");
const bases = process.argv.slice(1);
const firstLine = e => String((e && e.message) || e).split(/\r?\n/)[0];
// node 가 base 에서 위로 올라가며 보는 node_modules/typescript 가운데 있는 첫 자리. 있는지 모르면 그 이유를 돌려준다.
const present = base => {
  for (let dir = path.resolve(base); ; dir = path.dirname(dir)) {
    const candidate = path.join(dir, "node_modules", "typescript");
    try { fs.statSync(candidate); return candidate; } catch (e) {
      if (e.code !== "ENOENT" && e.code !== "ENOTDIR") return `${candidate}: ${firstLine(e)}`;
    }
    if (path.dirname(dir) === dir) return null;
  }
};
let ts = null;
let broken = null;
for (const base of bases) {
  let found;
  try {
    found = require.resolve("typescript", { paths: [base] });
  } catch (e) {
    // 그 자리에 패키지가 없을 때만 다음 자리로 넘어간다. node 는 읽지 못한 package.json 도 없는 것으로 보므로 폴더를 직접 본다.
    const there = present(base);
    if (e.code === "MODULE_NOT_FOUND" && firstLine(e) === "Cannot find module 'typescript'" && there === null) continue;
    broken = there === null ? `${base}: ${firstLine(e)}` : `${there}: ${firstLine(e)}`;
    break;
  }
  try { ts = require(found); } catch (e) { broken = `${found}: ${firstLine(e)}`; }
  break;
}
if (broken) {
  process.stdout.write(JSON.stringify({ error: "load", message: broken }));
} else if (!ts) {
  process.stdout.write(JSON.stringify({ error: "missing" }));
} else {
  const out = {};
  const K = ts.SyntaxKind;
  for (const f of JSON.parse(fs.readFileSync(0, "utf8"))) {
    const kind = f.endsWith(".tsx") ? ts.ScriptKind.TSX : f.endsWith(".jsx") ? ts.ScriptKind.JSX : /\.(js|mjs|cjs)$/.test(f) ? ts.ScriptKind.JS : ts.ScriptKind.TS;
    let text;
    try { text = fs.readFileSync(f, "utf8"); } catch (e) { out[f] = { error: String(e.message || e) }; continue; }
    const sf = ts.createSourceFile(f, text, ts.ScriptTarget.Latest, true, kind);
    const found = [];
    const emptyCatches = [];
    const add = lit => { if (lit && ts.isStringLiteralLike(lit)) found.push([sf.getLineAndCharacterOfPosition(lit.getStart(sf)).line + 1, lit.text]); };
    const visit = n => {
      if ((ts.isImportDeclaration(n) || ts.isExportDeclaration(n)) && n.moduleSpecifier) add(n.moduleSpecifier);
      else if (ts.isImportEqualsDeclaration(n) && ts.isExternalModuleReference(n.moduleReference)) add(n.moduleReference.expression);
      else if (ts.isCallExpression(n) && (n.expression.kind === K.ImportKeyword || (ts.isIdentifier(n.expression) && n.expression.text === "require"))) add(n.arguments[0]);
      else if (ts.isImportTypeNode(n) && ts.isLiteralTypeNode(n.argument)) add(n.argument.literal);
      else if (ts.isJSDocImportTag && ts.isJSDocImportTag(n)) add(n.moduleSpecifier);
      if (ts.isCatchClause(n) && n.block.statements.length === 0) emptyCatches.push(sf.getLineAndCharacterOfPosition(n.getStart(sf)).line + 1);
      if (n.jsDoc) n.jsDoc.forEach(visit);
      ts.forEachChild(n, visit);
    };
    visit(sf);
    const diagnostics = sf.parseDiagnostics.concat(sf.jsDocDiagnostics || []).slice(0, 3).map(d => {
      const pos = sf.getLineAndCharacterOfPosition(d.start || 0).line + 1;
      return [pos, ts.flattenDiagnosticMessageText(d.messageText, " ")];
    });
    out[f] = { imports: found, diagnostics, emptyCatches };
  }
  process.stdout.write(JSON.stringify({ version: ts.version, files: out }));
}
