// TypeScript 컴파일러로 파일을 읽는다. 인자는 typescript 패키지를 찾을 폴더(앞의 것부터), stdin 은 읽을 파일 경로의 JSON 배열이다.
// Python 판(archcheck.py)과 Rust 판(tsc.rs)이 같은 이 파일을 돌리고, stdout 을 아래 꼴과 똑같은지 검사한다. 다르면 도구 오류다.
//   {"error":"missing"}                     어느 폴더에서도 typescript 를 찾지 못했다
//   {"error":"load","message":글}           찾은 typescript 를 불러오지 못했다
//   {"version":글,"files":{경로:결과,...}}  경로는 stdin 의 경로와 같은 집합이다
//   결과 = {"error":글}                     파일을 읽지 못했다
//        | {"imports":[[줄,글],...],"diagnostics":[[줄,글],...],"emptyCatches":[줄,...]}
// 줄은 0 이상 2^32 미만의 정수다. 적힌 키 말고 다른 키는 없고, 한 객체에 같은 키가 두 번 나오지 않는다.
// null 이 들어갈 자리는 없다. 객체 자리에 배열은 오지 않는다. 출력은 UTF-8 이다. 이 꼴이 아니면 두 판 모두 응답 전체가 도구 오류다.
// 짝 없는 서로게이트(Rust 판의 문자열이 담지 못한다)는 message 에 없다. version 에 있으면 꼴이 아니다.
// 파일 결과의 글에 있으면, 응답 전체가 꼴에 맞을 때에 한해 그 파일만 읽지 못한 것(A12)이다.
const fs = require("fs");
const bases = process.argv.slice(1);
// 던진 값의 첫 줄. 줄은 CR, LF, CRLF, U+2028, U+2029 에서 끝난다. 문자열로 바꾸지 못하는 값도 있다. 짝 없는 서로게이트는 Rust 판이 담지 못해 U+FFFD 로 바꾼다.
const firstLine = e => {
  let text;
  try { text = String((e && e.message) || e); } catch { text = "문자열로 바꿀 수 없는 값을 던졌다"; }
  return text.split(/[\r\n\u2028\u2029]/)[0].replace(/[\ud800-\udbff](?![\udc00-\udfff])|(?<![\ud800-\udbff])[\udc00-\udfff]/g, "\ufffd");
};
let ts = null;
let broken = null;
// TypeScript 7 의 typescript 패키지는 파서를 내보내지 않는다. 그때는 별명으로 함께 깐 6 이나 다음 폴더의 것을 쓴다.
// 안내는 typescript6 별명으로 한다. @typescript/typescript6 을 npm 으로 깔면 서비스의 tsc 명령이 6 으로 바뀐다.
// 별명도 7 이 이미 깔린 곳에 더하면 tsc 를 6 으로 바꾼다. npm rebuild typescript 가 되돌린다(npm 11.5.1 실측).
let withoutParser = null;
const names = ["typescript", "typescript6", "@typescript/typescript6"];
// 찾는 일은 node 의 require.resolve 에 맡긴다. 그 폴더에서 패키지 자체를 찾지 못했거나 파서가 없을 때만 다음 것으로 간다.
for (const [base, name] of bases.flatMap(b => names.map(n => [b, n]))) {
  let found;
  try {
    found = require.resolve(name, { paths: [base] });
  } catch (e) {
    if (e.code === "MODULE_NOT_FOUND" && firstLine(e) === `Cannot find module '${name}'`) continue;
    // 패키지를 찾았지만 진입점을 정하지 못했다. 자리는 node 의 말에 있다. base(두 판이 다르다)나 e.path(경우마다 다르다)로 적지 않는다.
    broken = `require.resolve('${name}'): ${firstLine(e)}`;
    break;
  }
  try {
    const loaded = require(found);
    if (loaded === null || typeof loaded !== "object") broken = `${found}: 내보낸 값이 객체가 아니다`;
    else if (typeof loaded.createSourceFile !== "function") {
      if (!withoutParser) withoutParser = `${found}: 이 버전에는 검사기가 쓰는 파서가 없다. 서비스에서 npm install -D typescript6@npm:typescript@6 을 하고 이어서 npm rebuild typescript 를 한다`;
      continue;
    } else ts = loaded;
  } catch (e) {
    broken = `${found}: ${firstLine(e)}`;
  }
  break;
}
if (!ts && !broken) broken = withoutParser;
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
