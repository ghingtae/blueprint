const fs = require("fs");
const bases = process.argv.slice(1);
let ts = null;
for (const base of bases) {
  try { ts = require(require.resolve("typescript", { paths: [base] })); break; } catch (e) {}
}
if (!ts) {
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
