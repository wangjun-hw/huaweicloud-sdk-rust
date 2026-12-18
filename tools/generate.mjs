// Generates the Rust service crates from the Node.js SDK sources.
//
// Usage:
//   node tools/generate.mjs                 # generate all services
//   node tools/generate.mjs vpc ecs         # generate only the named services
//
// The generator parses the TypeScript sources with the TypeScript compiler API and emits
// serde models plus async client methods that build HttpRequestOptions for the Rust core.

import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import ts from 'typescript';

const here = path.dirname(fileURLToPath(import.meta.url));
const RUST_ROOT = path.resolve(here, '..');
const NODE_ROOT = path.resolve(RUST_ROOT, '..', 'huaweicloud-sdk-nodejs-v3');
const SRC_ROOT = path.join(NODE_ROOT, 'services');
const OUT_ROOT = path.join(RUST_ROOT, 'services');
const args = process.argv.slice(2).filter(a => !a.startsWith('--'));
const DRY_RUN = process.argv.includes('--dry-run');
const allServices = fs.readdirSync(SRC_ROOT, { withFileTypes: true }).filter(e => e.isDirectory()).map(e => e.name).sort();
const selected = args.length ? allServices.filter(s => args.includes(s)) : allServices;

const report = { services: [], errors: [], warnings: [], unsupportedParams: [], stats: { services: 0, versions: 0, models: 0, enums: 0, clients: 0, methods: 0 } };
const globalErrors = [];

function writeMaybe(file, content) {
  if (!DRY_RUN) fs.writeFileSync(file, content, 'utf8');
}

function isSimpleParamType(typeInfo) {
  if (!typeInfo) return true;
  const scalarCats = new Set(['string', 'number', 'bool', 'form', 'json']);
  return scalarCats.has(typeInfo.cat) || (typeInfo.cat === 'vec' && typeInfo.elem && scalarCats.has(typeInfo.elem.cat));
}

// ---------------------------------------------------------------------------
// Naming helpers
// ---------------------------------------------------------------------------
const RUST_KEYWORDS = new Set([
  'as', 'break', 'const', 'continue', 'crate', 'else', 'enum', 'extern', 'false', 'fn', 'for',
  'if', 'impl', 'in', 'let', 'loop', 'match', 'mod', 'move', 'mut', 'pub', 'ref', 'return',
  'self', 'Self', 'static', 'struct', 'super', 'trait', 'true', 'type', 'unsafe', 'use',
  'where', 'while', 'async', 'await', 'dyn', 'abstract', 'become', 'box', 'do', 'final',
  'macro', 'override', 'priv', 'typeof', 'unsized', 'virtual', 'yield', 'try', 'gen',
]);

function snakeCase(name) {
  let s = String(name)
    .replace(/([a-z0-9])([A-Z])/g, '$1_$2')
    .replace(/([A-Z]+)([A-Z][a-z])/g, '$1_$2')
    .replace(/[^A-Za-z0-9_]/g, '_')
    .replace(/_+/g, '_')
    .replace(/^_+|_+$/g, '')
    .toLowerCase();
  if (!s) s = 'field';
  if (/^[0-9]/.test(s)) s = '_' + s;
  return s;
}

function camelCase(name) {
  const parts = String(name).split(/[^A-Za-z0-9]+/).filter(Boolean);
  if (!parts.length) return String(name);
  return parts.map((p, i) => i === 0 ? p[0].toLowerCase() + p.slice(1) : p[0].toUpperCase() + p.slice(1)).join('');
}

function rustFieldIdent(base) {
  const s = snakeCase(base);
  return RUST_KEYWORDS.has(s) ? s + '_' : s;
}

function rustTypeIdent(name) {
  let s = String(name).replace(/[^A-Za-z0-9_]/g, '_');
  if (!s) s = 'Model';
  if (/^[0-9]/.test(s)) s = '_' + s;
  if (RUST_KEYWORDS.has(s)) s = s + '_';
  return s;
}

// Names that would shadow standard prelude items used unqualified by generated model code.
const RESERVED_MODEL_NAMES = new Set([
  'Option', 'Result', 'String', 'Vec', 'Box', 'Default', 'Clone', 'Copy', 'Debug', 'Send', 'Sync',
  'Sized', 'Drop', 'From', 'Into', 'ToOwned', 'ToString', 'Iterator', 'IntoIterator', 'Extend',
  'AsRef', 'AsMut', 'PartialEq', 'Eq', 'PartialOrd', 'Ord', 'Hash', 'TryFrom', 'TryInto',
]);

function baseTypeName(name) {
  const s = rustTypeIdent(name);
  return RESERVED_MODEL_NAMES.has(s) ? s + 'Model' : s;
}

function rustFnIdent(name, taken = new Set()) {
  let s = snakeCase(name);
  if (RUST_KEYWORDS.has(s)) s += '_';
  let base = s;
  let i = 2;
  while (taken.has(s)) s = `${base}_${i++}`;
  taken.add(s);
  return s;
}

function rustVariantIdent(name, taken, value) {
  let s = String(name).replace(/[^A-Za-z0-9_]/g, '_');
  if (!s) s = 'VALUE';
  if (/^[0-9]/.test(s)) s = '_' + s;
  if (RUST_KEYWORDS.has(s)) s += '_';
  let base = s;
  let i = 2;
  while (taken.has(s)) s = `${base}_${i++}`;
  taken.add(s);
  return s;
}

function quote(value) {
  return JSON.stringify(value);
}

// ---------------------------------------------------------------------------
// TypeScript type conversion
// ---------------------------------------------------------------------------
function typeNameNode(node) {
  if (!node) return '';
  if (ts.isIdentifier(node)) return node.text;
  if (ts.isQualifiedName(node)) return node.right.text;
  return node.getText();
}

function convertTypeNode(node, ctx) {
  if (!node) return { rust: 'serde_json::Value', cat: 'json' };
  if (ts.isParenthesizedTypeNode(node)) return convertTypeNode(node.type, ctx);
  if (ts.isTypeOperatorNode(node)) return convertTypeNode(node.type, ctx);

  if (node.kind === ts.SyntaxKind.StringKeyword || ts.isStringLiteral(node)) {
    return { rust: 'String', cat: 'string' };
  }
  if (node.kind === ts.SyntaxKind.NumberKeyword || ts.isNumericLiteral(node)) {
    return { rust: 'f64', cat: 'number' };
  }
  if (node.kind === ts.SyntaxKind.BooleanKeyword) {
    return { rust: 'bool', cat: 'bool' };
  }
  if (node.kind === ts.SyntaxKind.AnyKeyword) {
    return { rust: 'sdk_core::FormValue', cat: 'form' };
  }
  if (node.kind === ts.SyntaxKind.ObjectKeyword || node.kind === ts.SyntaxKind.UnknownKeyword) {
    return { rust: 'serde_json::Value', cat: 'json' };
  }
  if (node.kind === ts.SyntaxKind.NullKeyword || node.kind === ts.SyntaxKind.UndefinedKeyword) {
    return { rust: 'serde_json::Value', cat: 'json' };
  }

  if (ts.isArrayTypeNode(node)) {
    const elem = convertTypeNode(node.elementType, ctx);
    return { rust: `Vec<${elem.rust}>`, cat: 'vec', elem };
  }

  if (ts.isTypeReferenceNode(node)) {
    const name = typeNameNode(node.typeName);
    const args = node.typeArguments || [];
    if (name === 'Array' && args.length === 1) {
      const elem = convertTypeNode(args[0], ctx);
      return { rust: `Vec<${elem.rust}>`, cat: 'vec', elem };
    }
    if (name === 'Record' && args.length === 2) {
      const value = convertTypeNode(args[1], ctx);
      return { rust: `std::collections::HashMap<String, ${value.rust}>`, cat: 'map', value };
    }
    if (ctx.enums.has(name)) {
      const enumInfo = ctx.enums.get(name);
      const rustName = enumInfo.rustName;
      if (enumInfo.kind === 'number') return { rust: 'f64', cat: 'number', enumName: rustName };
      if (enumInfo.kind === 'string') return { rust: 'String', cat: 'string', enumName: rustName };
      return { rust: 'serde_json::Value', cat: 'json' };
    }
    if (ctx.classes.has(name)) {
      return { rust: ctx.classes.get(name).rustName, cat: 'model', modelName: ctx.classes.get(name).rustName, tsName: name };
    }
    if (name === 'SdkResponse' || name === 'Date' || name === 'Buffer' || name === 'Blob' || name === 'Error') {
      return { rust: 'serde_json::Value', cat: 'json' };
    }
    ctx.unresolved.add(name);
    return { rust: 'serde_json::Value', cat: 'json', unresolved: name };
  }

  if (ts.isTypeLiteralNode(node)) {
    for (const member of node.members) {
      if (ts.isIndexSignatureDeclaration(member) && member.type) {
        const value = convertTypeNode(member.type, ctx);
        return { rust: `std::collections::HashMap<String, ${value.rust}>`, cat: 'map', value };
      }
      if (ts.isPropertySignature(member) && member.type) {
        // A plain anonymous object type: represent it as JSON.
        return { rust: 'serde_json::Value', cat: 'json' };
      }
    }
    return { rust: 'serde_json::Value', cat: 'json' };
  }

  if (ts.isUnionTypeNode(node)) {
    const members = node.types.filter(t => !(
      t.kind === ts.SyntaxKind.UndefinedKeyword || t.kind === ts.SyntaxKind.NullKeyword ||
      t.kind === ts.SyntaxKind.NeverKeyword
    ));
    if (members.length === 0) return { rust: 'serde_json::Value', cat: 'json' };
    if (members.length === 1) return convertTypeNode(members[0], ctx);
    // Choose the most permissive-but-useful representation.
    const converted = members.map(m => convertTypeNode(m, ctx));
    if (converted.some(c => c.cat === 'form')) return { rust: 'sdk_core::FormValue', cat: 'form' };
    const stringish = converted.every(c => c.cat === 'string' || c.cat === 'number' || c.cat === 'bool');
    const hasString = converted.some(c => c.cat === 'string');
    if (hasString) {
      // `Enum | string` is the common generated pattern and is represented as String.
      // If the TypeScript member list is a string literal union, also use String.
      return { rust: 'String', cat: 'string' };
    }
    if (converted.every(c => c.cat === 'number')) return { rust: 'f64', cat: 'number' };
    if (converted.every(c => c.cat === 'bool')) return { rust: 'bool', cat: 'bool' };
    if (stringish) return { rust: 'serde_json::Value', cat: 'json' };
    return { rust: 'serde_json::Value', cat: 'json' };
  }

  if (ts.isIntersectionTypeNode(node)) {
    return { rust: 'serde_json::Value', cat: 'json' };
  }
  if (ts.isTupleTypeNode(node)) {
    return { rust: 'Vec<serde_json::Value>', cat: 'vec', elem: { rust: 'serde_json::Value', cat: 'json' } };
  }

  ctx.unresolved.add(`syntax:${ts.SyntaxKind[node.kind]}`);
  return { rust: 'serde_json::Value', cat: 'json' };
}

// ---------------------------------------------------------------------------
// Model parsing
// ---------------------------------------------------------------------------
function parseEnumDeclaration(st, ctx) {
  const tsName = st.name.text;
  const values = [];
  const kinds = new Set();
  for (const member of st.members) {
    let value;
    let kind;
    if (member.initializer) {
      if (ts.isStringLiteral(member.initializer)) {
        value = member.initializer.text;
        kind = 'string';
      } else if (ts.isNumericLiteral(member.initializer)) {
        value = member.initializer.text;
        kind = 'number';
      } else if (ts.isPrefixUnaryExpression(member.initializer) && member.initializer.operator === ts.SyntaxKind.MinusToken && ts.isNumericLiteral(member.initializer.operand)) {
        value = '-' + member.initializer.operand.text;
        kind = 'number';
      } else {
        value = member.initializer.getText();
        kind = 'other';
      }
    } else {
      value = undefined;
      kind = 'other';
    }
    kinds.add(kind);
    values.push({ name: member.name.getText().replace(/^['"]|['"]$/g, ''), value, kind });
  }
  const kind = kinds.size === 1 ? [...kinds][0] : 'mixed';
  // Enum names that collide with class names get a suffix so both can live in one module.
  let rustName = baseTypeName(tsName);
  if (ctx.classNameSet.has(rustName)) rustName = rustName + '_Enum';
  while (ctx.usedTypeNames.has(rustName)) rustName += '_';
  ctx.usedTypeNames.add(rustName);
  const taken = new Set();
  const variants = values.map(v => ({
    rustName: rustVariantIdent(v.name, taken, v.value),
    originalName: v.name,
    value: v.value,
    kind: v.kind,
  }));
  ctx.enums.set(tsName, { tsName, rustName, kind, variants });
}

function parseModelFile(file, ctx, parseEnumsOnly = false) {
  const text = fs.readFileSync(file, 'utf8');
  const sf = ts.createSourceFile(file, text, ts.ScriptTarget.Latest, true, ts.ScriptKind.TS);

  const enumDecls = [];
  const classDecls = [];
  for (const st of sf.statements) {
    if (ts.isEnumDeclaration(st)) { enumDecls.push(st); }
    if (ts.isClassDeclaration(st) && st.name) classDecls.push(st);
  }

  if (parseEnumsOnly) {
    for (const st of enumDecls) parseEnumDeclaration(st, ctx);
    return;
  }

  for (const st of classDecls) {
    const tsName = st.name.text;
    const base = st.heritageClauses?.find(h => h.token === ts.SyntaxKind.ExtendsKeyword)?.types[0]?.expression.getText(sf) || '';
    let cls = ctx.classes.get(tsName);
    if (!cls) {
      let rustName = baseTypeName(tsName);
      while (ctx.usedTypeNames.has(rustName)) rustName += '_';
      ctx.usedTypeNames.add(rustName);
      cls = { tsName, rustName, file, base, isResponse: base === 'SdkResponse', fields: [], getters: new Map() };
      ctx.classes.set(tsName, cls);
      ctx.classesByRust.set(rustName, cls);
      ctx.classNameSet.add(rustName);
    } else {
      cls.file = file;
      cls.base = base;
      cls.isResponse = base === 'SdkResponse';
      cls.fields = [];
      cls.getters = new Map();
    }

    // Map accessor names to raw wire names.
    const getterByRaw = new Map();
    for (const member of st.members) {
      if (ts.isGetAccessorDeclaration(member)) {
        const body = member.body?.getText(sf) || '';
        const m = body.match(/return\s+this\[['"]([^'"]+)['"]\]/) || body.match(/return\s+this\.([A-Za-z_$][\w$]*)/);
        if (m) {
          const raw = m[1];
          const getterName = member.name.getText(sf);
          if (!getterByRaw.has(raw)) getterByRaw.set(raw, getterName);
          cls.getters.set(getterName, raw);
        }
      }
    }

    const reserved = new Set();
    if (cls.isResponse) { reserved.add('http_status_code'); reserved.add('raw_body'); }
    const usedFields = new Set();

    for (const member of st.members) {
      if (!ts.isPropertyDeclaration(member)) continue;
      const mods = (member.modifiers || []).map(m => m.kind);
      if (mods.includes(ts.SyntaxKind.StaticKeyword)) continue;
      let raw;
      if (ts.isStringLiteral(member.name) || ts.isNumericLiteral(member.name)) raw = member.name.text;
      else raw = member.name.getText(sf);
      if (!raw) continue;
      if (member.type === undefined) {
        ctx.warnings.push(`${path.relative(NODE_ROOT, file)}: property ${tsName}.${raw} has no type`);
      }
      const typeInfo = convertTypeNode(member.type, ctx);
      const getterName = getterByRaw.get(raw);
      const propertyIsPublicIdentifier = ts.isIdentifier(member.name) && mods.includes(ts.SyntaxKind.PublicKeyword);
      const primaryAccessor = getterName || (propertyIsPublicIdentifier ? raw : camelCase(raw));
      const aliases = new Set([raw, primaryAccessor, camelCase(raw)]);
      if (getterName) aliases.add(getterName);
      for (const [g, r] of cls.getters) if (r === raw) aliases.add(g);

      let identBase = snakeCase(primaryAccessor);
      let fieldIdent = rustFieldIdent(primaryAccessor);
      if (reserved.has(identBase)) { identBase += '_field'; fieldIdent = rustFieldIdent(identBase); }
      let n = 2;
      while (usedFields.has(fieldIdent) || usedFields.has(identBase)) {
        identBase = `${snakeCase(primaryAccessor)}_${n++}`;
        fieldIdent = rustFieldIdent(identBase);
        if (reserved.has(identBase)) { identBase += '_field'; fieldIdent = rustFieldIdent(identBase); }
      }
      usedFields.add(fieldIdent);
      usedFields.add(identBase);
      cls.fields.push({
        raw, aliases, primaryAccessor, identBase, fieldIdent,
        withName: 'with_' + identBase,
        typeInfo,
        optional: true,
      });
    }

    if (cls.isResponse) {
      cls.fields.push(
        { raw: 'http_status_code', synthetic: true, fieldIdent: 'http_status_code', identBase: 'http_status_code', typeInfo: { rust: 'Option<u16>', cat: 'u16' }, aliases: new Set(), optional: true },
        { raw: 'raw_body', synthetic: true, fieldIdent: 'raw_body', identBase: 'raw_body', typeInfo: { rust: 'Option<Vec<u8>>', cat: 'bytes' }, aliases: new Set(), optional: true },
      );
    }
    ctx.models.push(cls);
  }
}

// ---------------------------------------------------------------------------
// Rust code emission for models
// ---------------------------------------------------------------------------
function emitEnum(enumInfo) {
  const lines = [];
  lines.push(`/// Generated enum corresponding to the TypeScript enum \`${enumInfo.tsName}\`.`);
  lines.push(`#[allow(non_camel_case_types)]`);
  lines.push(`#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]`);
  lines.push(`pub enum ${enumInfo.rustName} {`);
  for (const v of enumInfo.variants) {
    lines.push(`    ${v.rustName},`);
  }
  lines.push('}');
  lines.push(`impl ${enumInfo.rustName} {`);
  if (enumInfo.kind === 'number') {
    lines.push(`    /// Numeric value of this variant.`);
    lines.push(`    pub fn as_f64(&self) -> f64 {`);
    lines.push(`        match self {`);
    for (const v of enumInfo.variants) {
      const num = Number(v.value);
      const literal = Number.isFinite(num) ? (Number.isInteger(num) ? `${num}.0` : `${num}`) : '0.0';
      lines.push(`            Self::${v.rustName} => ${literal},`);
    }
    lines.push(`        }`);
    lines.push(`    }`);
    lines.push(`}`);
    lines.push(`impl From<${enumInfo.rustName}> for f64 {`);
    lines.push(`    fn from(value: ${enumInfo.rustName}) -> Self { value.as_f64() }`);
    lines.push(`}`);
  } else {
    lines.push(`    /// String value of this variant.`);
    lines.push(`    pub fn as_str(&self) -> &'static str {`);
    lines.push(`        match self {`);
    for (const v of enumInfo.variants) lines.push(`            Self::${v.rustName} => ${quote(v.value ?? '')},`);
    lines.push(`        }`);
    lines.push(`    }`);
    lines.push(`}`);
    lines.push(`impl From<${enumInfo.rustName}> for String {`);
    lines.push(`    fn from(value: ${enumInfo.rustName}) -> Self { value.as_str().to_string() }`);
    lines.push(`}`);
    lines.push(`impl std::fmt::Display for ${enumInfo.rustName} {`);
    lines.push(`    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str(self.as_str()) }`);
    lines.push(`}`);
  }
  return lines.join('\n');
}

function emitModel(cls) {
  const lines = [];
  lines.push(`/// Generated model corresponding to the TypeScript class \`${cls.tsName}\`.`);
  lines.push(`#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]`);
  lines.push(`pub struct ${cls.rustName} {`);
  for (const field of cls.fields) {
    if (field.synthetic) {
      lines.push(`    #[serde(skip)]`);
      lines.push(`    pub ${field.fieldIdent}: ${field.typeInfo.rust},`);
    } else {
      const attrs = ['default', 'skip_serializing_if = "Option::is_none"'];
      const renameNeeded = field.raw !== field.fieldIdent;
      if (renameNeeded) attrs.push(`rename = ${quote(field.raw)}`);
      if (field.typeInfo.rust.startsWith('Option<')) {
        lines.push(`    #[serde(${attrs.join(', ')})]`);
        lines.push(`    pub ${field.fieldIdent}: ${field.typeInfo.rust},`);
      } else {
        // Direct model references are boxed to support recursive model definitions.
        const fieldRust = field.typeInfo.cat === 'model' ? `Box<${field.typeInfo.rust}>` : field.typeInfo.rust;
        lines.push(`    #[serde(${attrs.join(', ')})]`);
        lines.push(`    pub ${field.fieldIdent}: Option<${fieldRust}>,`);
      }
    }
  }
  lines.push('}');
  lines.push(`impl ${cls.rustName} {`);
  lines.push(`    /// Create an empty instance of this model.`);
  lines.push(`    pub fn new() -> Self { Self::default() }`);
  for (const field of cls.fields) {
    if (field.synthetic) continue;
    const fieldRust = field.typeInfo.cat === 'model' ? `Box<${field.typeInfo.rust}>` : field.typeInfo.rust;
    lines.push(`    /// Set \`${field.raw}\`.`);
    lines.push(`    pub fn ${field.withName}(mut self, value: impl Into<${fieldRust}>) -> Self {`);
    lines.push(`        self.${field.fieldIdent} = Some(value.into());`);
    lines.push(`        self`);
    lines.push(`    }`);
  }
  lines.push(`}`);
  if (cls.isResponse) {
    lines.push(`impl sdk_core::SdkResponse for ${cls.rustName} {`);
    lines.push(`    fn http_status_code(&self) -> Option<u16> { self.http_status_code }`);
    lines.push(`    fn set_http_status_code(&mut self, status_code: u16) { self.http_status_code = Some(status_code); }`);
    lines.push(`    fn raw_body(&self) -> Option<&[u8]> { self.raw_body.as_deref() }`);
    lines.push(`    fn set_raw_body(&mut self, data: Vec<u8>) { self.raw_body = Some(data); }`);
    lines.push(`}`);
  }
  return lines.join('\n');
}

function emitModels(ctx) {
  const parts = [];
  for (const e of ctx.enums.values()) parts.push(emitEnum(e));
  for (const m of ctx.models) parts.push(emitModel(m));
  return parts.join('\n\n');
}

// ---------------------------------------------------------------------------
// Region parsing
// ---------------------------------------------------------------------------
function emitRegion(file) {
  const text = fs.readFileSync(file, 'utf8');
  const sf = ts.createSourceFile(file, text, ts.ScriptTarget.Latest, true, ts.ScriptKind.TS);
  let className = null;
  const regions = [];
  for (const st of sf.statements) {
    if (!ts.isClassDeclaration(st) || !st.name) continue;
    className = st.name.text;
    for (const member of st.members) {
      if (ts.isPropertyDeclaration(member) && member.modifiers?.some(m => m.kind === ts.SyntaxKind.StaticKeyword) && member.initializer && ts.isNewExpression(member.initializer)) {
        const args = member.initializer.arguments || [];
        if (args.length >= 2 && ts.isStringLiteral(args[0])) {
          const id = args[0].text;
          let endpoints = [];
          if (ts.isArrayLiteralExpression(args[1])) {
            endpoints = args[1].elements.filter(ts.isStringLiteral).map(e => e.text);
          } else if (ts.isStringLiteral(args[1])) {
            endpoints = [args[1].text];
          }
          if (endpoints.length) {
            regions.push({ constName: member.name.getText(sf), id, endpoints });
          }
        }
      }
    }
  }
  if (!className) return null;
  const taken = new Set();
  for (const region of regions) region.fnName = rustFnIdent(region.constName, taken);
  const lines = [];
  lines.push(`/// Generated region helpers corresponding to the TypeScript class \`${className}\`.`);
  lines.push(`#[derive(Debug, Clone, Copy, Default)]`);
  lines.push(`pub struct ${className};`);
  lines.push(`impl ${className} {`);
  for (const region of regions) {
    const endpoints = region.endpoints.map(quote).join(', ');
    lines.push(`    /// Region \`${region.id}\`.`);
    lines.push(`    pub fn ${region.fnName}() -> sdk_core::Region {`);
    lines.push(`        sdk_core::Region::new(${quote(region.id)}, [${endpoints}])`);
    lines.push(`    }`);
  }
  lines.push(`    /// Look up a region by its region id.`);
  lines.push(`    pub fn value_of(region_id: &str) -> Result<sdk_core::Region, sdk_core::SdkError> {`);
  lines.push(`        if region_id.is_empty() {`);
  lines.push(`            return Err(sdk_core::SdkError::sdk_exception("Unexpected empty parameter: regionId."));`);
  lines.push(`        }`);
  lines.push(`        match region_id {`);
  for (const region of regions) {
    lines.push(`            ${quote(region.id)} => Ok(Self::${region.fnName}()),`);
  }
  lines.push(`            _ => Err(sdk_core::SdkError::sdk_exception(format!("Unexpected regionId: {region_id}."))),`);
  lines.push(`        }`);
  lines.push(`    }`);
  lines.push('}');
  return lines.join('\n');
}

// ---------------------------------------------------------------------------
// Client parameter parsing
// ---------------------------------------------------------------------------
function walk(node, fn) {
  fn(node);
  ts.forEachChild(node, child => walk(child, fn));
}

function stringLiteralText(node) {
  if (!node) return null;
  if (ts.isStringLiteral(node) || ts.isNoSubstitutionTemplateLiteral(node)) return node.text;
  return null;
}

function expressionPath(node, rootName) {
  if (ts.isIdentifier(node)) return node.text === rootName ? [] : null;
  if (ts.isParenthesizedExpression(node) || ts.isNonNullExpression(node) || ts.isAsExpression(node)) return expressionPath(node.expression, rootName);
  if (ts.isPropertyAccessExpression(node)) {
    const base = expressionPath(node.expression, rootName);
    if (base) return [...base, node.name.getText()];
    return null;
  }
  if (ts.isElementAccessExpression(node)) {
    const base = expressionPath(node.expression, rootName);
    if (base) {
      const lit = stringLiteralText(node.argumentExpression) ?? (ts.isNumericLiteral(node.argumentExpression) ? node.argumentExpression.text : null);
      if (lit !== null) return [...base, lit];
    }
    return null;
  }
  return null;
}

function parseLocalRhs(node) {
  if (!node) return null;
  if (ts.isIdentifier(node)) return { kind: 'local', name: node.text };
  if (stringLiteralText(node) !== null) return { kind: 'literal', value: stringLiteralText(node) };
  if (ts.isAsExpression(node) || ts.isParenthesizedExpression(node) || ts.isNonNullExpression(node)) return parseLocalRhs(node.expression);
  if (ts.isCallExpression(node) && node.expression.getText() === 'String' && node.arguments.length === 1) {
    const inner = parseLocalRhs(node.arguments[0]);
    if (inner) return inner;
  }
  if (ts.isCallExpression(node)) {
    const text = node.getText();
    const m = text.match(/^String\(([A-Za-z_$][\w$]*)\)$/);
    if (m) return { kind: 'local', name: m[1] };
    // e.g. files.join(COLLECTION_FORMATS.csv)
    if (ts.isPropertyAccessExpression(node.expression) && node.expression.name.getText() === 'join') {
      const inner = parseLocalRhs(node.expression.expression);
      if (inner) return { ...inner, join: true };
    }
  }
  return null;
}

function findOptionsLiteral(methodBody, sf) {
  let result = null;
  for (const st of methodBody.statements) {
    if (ts.isVariableStatement(st)) {
      for (const d of st.declarationList.declarations) {
        if (d.name.getText(sf) === 'options' && d.initializer && ts.isObjectLiteralExpression(d.initializer)) result = d.initializer;
      }
    }
  }
  return result;
}

function optionString(opt, key, sf) {
  for (const p of opt.properties) {
    if (ts.isPropertyAssignment(p) && p.name.getText(sf) === key) {
      const lit = stringLiteralText(p.initializer);
      if (lit !== null) return lit;
    }
  }
  return null;
}

function parseParamCreater(file) {
  const text = fs.readFileSync(file, 'utf8');
  const sf = ts.createSourceFile(file, text, ts.ScriptTarget.Latest, true, ts.ScriptKind.TS);
  let clientClass = null;
  let pcObject = null;
  for (const st of sf.statements) {
    if (ts.isClassDeclaration(st) && st.name?.text.endsWith('Client')) clientClass = st;
    if (ts.isVariableStatement(st)) {
      for (const d of st.declarationList.declarations) {
        if (d.name.getText(sf) === 'ParamCreater' && d.initializer) {
          let n = d.initializer;
          if (ts.isArrowFunction(n) || ts.isFunctionExpression(n)) n = n.body;
          if (ts.isBlock(n)) n = n.statements.find(s => ts.isReturnStatement(s))?.expression;
          if (n && ts.isObjectLiteralExpression(n)) pcObject = n;
        }
      }
    }
  }
  if (!clientClass || !pcObject) return { clientClass, methods: new Map(), sf, file };
  const paramMethods = new Map();
  for (const prop of pcObject.properties) {
    if (!ts.isMethodDeclaration(prop) || !prop.body) continue;
    const name = prop.name.getText(sf);
    const requestParamName = prop.parameters[0]?.name.getText(sf) || null;
    const info = { name, requestParamName, localMap: new Map(), required: [], query: [], headers: [], forms: [], pathParams: [], bodyKind: 'none', bodyLocal: null, method: null, url: null, contentType: null, issues: [] };
    const bodyText = prop.body.getText(sf);
    // options metadata
    const opt = findOptionsLiteral(prop.body, sf);
    if (opt) {
      info.method = optionString(opt, 'method', sf);
      info.url = optionString(opt, 'url', sf);
      info.contentType = optionString(opt, 'contentType', sf);
    } else {
      info.issues.push('missing options literal');
    }
    // extraction block (the instanceof check is nested inside the null check)
    walk(prop.body, node => {
      if (ts.isIfStatement(node) && node.expression.getText(sf).includes('instanceof') && requestParamName) {
        walk(node.thenStatement, inner => {
          if (ts.isBinaryExpression(inner) && inner.operatorToken.kind === ts.SyntaxKind.EqualsToken && ts.isIdentifier(inner.left)) {
            const p = expressionPath(inner.right, requestParamName);
            if (p && p.length > 0) info.localMap.set(inner.left.text, p);
          }
        });
      }
    });
    // required params
    for (const m of bodyText.matchAll(/throw new RequiredError\('([^']+)'/g)) info.required.push(m[1]);
    // header/query/path/form assignments
    walk(prop.body, node => {
      if (ts.isBinaryExpression(node) && node.operatorToken.kind === ts.SyntaxKind.EqualsToken && ts.isElementAccessExpression(node.left)
        && ts.isIdentifier(node.left.expression)) {
        const container = node.left.expression.text;
        const wire = stringLiteralText(node.left.argumentExpression);
        if (wire === null) return;
        if (container === 'localVarHeaderParameter') {
          const rhs = parseLocalRhs(node.right);
          if (rhs) info.headers.push({ wire, ...rhs });
          else info.issues.push(`unparsed header rhs ${wire}=${node.right.getText(sf)}`);
        } else if (container === 'localVarQueryParameter') {
          const rhs = parseLocalRhs(node.right);
          if (rhs && rhs.kind === 'local') info.query.push({ wire, local: rhs.name });
          else info.issues.push(`unparsed query rhs ${wire}=${node.right.getText(sf)}`);
        }
      }
      if (ts.isBinaryExpression(node) && node.operatorToken.kind === ts.SyntaxKind.EqualsToken
        && node.left.getText(sf) === 'options.pathParams' && ts.isObjectLiteralExpression(node.right)) {
        for (const p of node.right.properties) {
          if (ts.isPropertyAssignment(p)) {
            const wire = stringLiteralText(p.name) ?? p.name.getText(sf).replace(/^['"]|['"]$/g, '');
            const rhs = parseLocalRhs(p.initializer);
            if (rhs && rhs.kind === 'local') info.pathParams.push({ wire, local: rhs.name });
            else info.issues.push(`unparsed path param ${wire}=${p.initializer.getText(sf)}`);
          }
        }
      }
      if (ts.isCallExpression(node) && ts.isPropertyAccessExpression(node.expression)
        && ts.isIdentifier(node.expression.expression) && node.expression.expression.text === 'localVarFormParams'
        && ['append', 'set'].includes(node.expression.name.getText())) {
        if (node.arguments.length >= 2) {
          const wire = stringLiteralText(node.arguments[0]);
          const rhs = parseLocalRhs(node.arguments[1]);
          if (wire !== null && rhs && rhs.kind === 'local') info.forms.push({ wire, local: rhs.name, join: !!rhs.join });
          else info.issues.push(`unparsed form param ${wire}=${node.arguments[1].getText(sf)}`);
        }
      }
    });
    // body classification
    if (/options\.data\s*=\s*localVarFormParams\.toString\(\)/.test(bodyText) || /options\.data\s*=\s*localVarFormParams;/.test(bodyText)) {
      info.bodyKind = 'form';
    } else {
      const bm = bodyText.match(/options\.data\s*=\s*([A-Za-z_$][\w$]*)\s*!==\s*undefined\s*\?\s*\1\s*:\s*\{\}/);
      if (bm) { info.bodyKind = 'json'; info.bodyLocal = bm[1]; }
      else if (!/options\.data\s*=/.test(bodyText) || /options\.data\s*=\s*undefined/.test(bodyText)) info.bodyKind = 'none';
      else info.issues.push('unrecognized options.data assignment');
    }
    if (info.bodyKind === 'json' && !info.localMap.has(info.bodyLocal)) info.issues.push(`body local ${info.bodyLocal} not found in request extraction`);
    paramMethods.set(name, info);
  }
  return { clientClass, methods: paramMethods, sf, file };
}

function parseResponseHeaders(methodText) {
  const m = methodText.match(/options\['responseHeaders'\]\s*=\s*\[([^\]]*)\]/);
  if (!m) return [];
  const result = [];
  for (const sm of m[1].matchAll(/'([^']*)'|"([^"]*)"/g)) result.push(sm[1] ?? sm[2]);
  return result;
}

function resolvePath(ctx, classInfo, pathParts) {
  // Returns { field, typeInfo } or null.
  let currentClass = classInfo;
  let field = null;
  let typeInfo = null;
  for (let i = 0; i < pathParts.length; i++) {
    const part = pathParts[i];
    let aliasField = null;
    if (currentClass) {
      for (const f of currentClass.fields) {
        if (f.synthetic) continue;
        if (f.aliases.has(part) || f.raw === part || f.primaryAccessor === part) { aliasField = f; break; }
      }
    }
    if (!aliasField) {
      // fallback: match camelCase
      if (currentClass) {
        for (const f of currentClass.fields) {
          if (f.synthetic) continue;
          if (camelCase(f.raw) === part || snakeCase(f.raw) === snakeCase(part)) { aliasField = f; break; }
        }
      }
    }
    if (!aliasField) return null;
    field = aliasField;
    typeInfo = aliasField.typeInfo;
    if (i < pathParts.length - 1) {
      const nextClass = ctx.classes.get(typeInfo.tsName) || ctx.classesByRust.get(typeInfo.modelName);
      if (!nextClass) return null;
      currentClass = nextClass;
    }
  }
  return { field, typeInfo };
}

// Some generated Node.js clients reference request properties that are missing from the
// generated request model (a bug in the upstream generator). Add the missing field as a
// JSON value so the operation remains callable instead of dropping it.
function ensurePath(ctx, classInfo, pathParts) {
  let currentClass = classInfo;
  for (let i = 0; i < pathParts.length; i++) {
    const part = pathParts[i];
    let field = currentClass.fields.find(f => !f.synthetic && (f.aliases.has(part) || f.raw === part || f.primaryAccessor === part));
    if (!field) {
      field = currentClass.fields.find(f => !f.synthetic && (camelCase(f.raw) === part || snakeCase(f.raw) === snakeCase(part)));
    }
    if (!field) {
      const camel = camelCase(part);
      const identBase = snakeCase(camel);
      const fieldIdent = rustFieldIdent(camel);
      field = {
        raw: part,
        aliases: new Set([part, camel]),
        primaryAccessor: camel,
        identBase,
        fieldIdent,
        withName: 'with_' + identBase,
        typeInfo: { rust: 'serde_json::Value', cat: 'json' },
        optional: true,
        addedByGenerator: true,
      };
      currentClass.fields.push(field);
      report.warnings.push(`added missing request property ${currentClass.tsName}.${part} referenced by a client method`);
    }
    if (i < pathParts.length - 1) {
      const nextClass = ctx.classes.get(field.typeInfo.tsName) || ctx.classesByRust.get(field.typeInfo.modelName);
      if (!nextClass) return false;
      currentClass = nextClass;
    }
  }
  return true;
}

function emitExtraction(localName, pathParts, requestTypeName, ctx, requestClass) {
  // Build a Rust expression yielding Option<InnerType>.
  let expr = `request.${pathParts[0].startsWith('__') ? pathParts[0].slice(2) : ''}`;
  const resolved = resolvePath(ctx, requestClass, pathParts);
  // Use actual Rust field identifiers through resolution.
  let js = 'request';
  let rustExpr = 'request';
  let currentClass = requestClass;
  for (const part of pathParts) {
    if (!currentClass) return `None`;
    let f = currentClass.fields.find(x => !x.synthetic && (x.aliases.has(part) || x.raw === part || x.primaryAccessor === part));
    if (!f) f = currentClass.fields.find(x => !x.synthetic && (camelCase(x.raw) === part || snakeCase(x.raw) === snakeCase(part)));
    if (!f) return `None`;
    if (rustExpr === 'request') {
      rustExpr = `request.${f.fieldIdent}.clone()`;
    } else {
      rustExpr = `${rustExpr}.as_ref().and_then(|value| value.${f.fieldIdent}.clone())`;
    }
    if (part !== pathParts[pathParts.length - 1]) {
      const next = ctx.classes.get(f.typeInfo.tsName) || ctx.classesByRust.get(f.typeInfo.modelName);
      if (!next) return `None`;
      currentClass = next;
    }
  }
  return rustExpr;
}

function paramToRustExpr(localVar, requiredSet) {
  return requiredSet.has(localVar) ? localVar : `${localVar}.as_ref()`;
}

function emitQueryPush(typeInfo, wire, varName, required) {
  // Use push_query_param for scalar/value/vector-of-scalar types; JSON fall back for maps/models.
  const scalarCats = new Set(['string', 'number', 'bool', 'form', 'json']);
  const supported = scalarCats.has(typeInfo.cat) || (typeInfo.cat === 'vec' && scalarCats.has(typeInfo.elem.cat));
  if (supported) {
    if (required) return `    sdk_core::util::push_query_param(&mut query_params, ${quote(wire)}, &${varName});`;
    return `    if let Some(value) = ${varName}.as_ref() {\n        sdk_core::util::push_query_param(&mut query_params, ${quote(wire)}, value);\n    }`;
  }
  if (required) return `    query_params.push((${quote(wire)}.to_string(), serde_json::to_string(&${varName})?));`;
  return `    if let Some(value) = ${varName}.as_ref() {\n        query_params.push((${quote(wire)}.to_string(), serde_json::to_string(value)?));\n    }`;
}

function emitHeaderInsert(typeInfo, wire, varName, required, literal) {
  if (literal !== undefined) {
    return `    headers.insert(${quote(wire)}.to_string(), ${quote(literal)}.to_string());`;
  }
  const simple = isSimpleParamType(typeInfo);
  if (required) {
    const expr = simple
      ? `sdk_core::util::param_to_string(&${varName})`
      : `serde_json::to_string(&${varName})?`;
    return `    headers.insert(${quote(wire)}.to_string(), ${expr});`;
  }
  const expr = simple
    ? `sdk_core::util::param_to_string(value)`
    : `serde_json::to_string(value)?`;
  return `    if let Some(value) = ${varName}.as_ref() {\n        headers.insert(${quote(wire)}.to_string(), ${expr});\n    }`;
}

function emitFormPush(typeInfo, wire, varName, required, join) {
  const supported = ['string', 'number', 'bool', 'form', 'json'].includes(typeInfo.cat)
    || (typeInfo.cat === 'vec' && ['string', 'number', 'bool', 'form', 'json'].includes(typeInfo.elem.cat));
  const apply = (valueExpr, indent) => {
    if (supported && !join) return `${indent}sdk_core::IntoFormParts::into_form_parts(&${valueExpr}, ${quote(wire)}, &mut form_parts);`;
    if (join) return `${indent}form_parts.push((${quote(wire)}.to_string(), sdk_core::FormValue::Text(${valueExpr}.iter().map(|v| sdk_core::util::param_to_string(v)).collect::<Vec<_>>().join(","))));`;
    return `${indent}form_parts.push((${quote(wire)}.to_string(), sdk_core::FormValue::Text(serde_json::to_string(&${valueExpr})?)));`;
  };
  if (required) return apply(varName, '    ');
  return `    if let Some(value) = ${varName}.as_ref() {\n${apply('value', '        ')}\n    }`;
}

// ---------------------------------------------------------------------------
// Client generation
// ---------------------------------------------------------------------------
function generateClient(ctx, clientFile, outDir, versionName) {
  const parsed = parseParamCreater(clientFile);
  const { clientClass, methods, sf } = parsed;
  if (!clientClass) {
    ctx.errors.push(`${path.relative(NODE_ROOT, clientFile)}: no client class`);
    return '';
  }
  const clientName = clientClass.name.text;
  const clientRustName = rustTypeIdent(clientName);
  ctx.stats.clients++;
  const lines = [];
  lines.push(`/// Client for the Huawei Cloud ${ctx.serviceName} ${versionName} API.`);
  lines.push(`#[derive(Clone)]`);
  lines.push(`pub struct ${clientRustName} {`);
  lines.push(`    hc_client: HcClient,`);
  lines.push(`}`);
  lines.push('');
  // A few generated clients customise their builder, notably iotda (derived auth service).
  let derivedAuthServiceName = null;
  for (const member of clientClass.members) {
    if (ts.isMethodDeclaration(member) && member.name.getText(sf) === 'newBuilder') {
      const text = member.getText(sf);
      const m = text.match(/withDerivedAuthServiceName\(\s*['"]([^'"]+)['"]\s*\)/);
      if (m) derivedAuthServiceName = m[1];
    }
  }
  lines.push(`impl ${clientRustName} {`);
  lines.push(`    /// Create a builder for this client.`);
  lines.push(`    pub fn new_builder() -> ClientBuilder<${clientRustName}> {`);
  if (derivedAuthServiceName) {
    lines.push(`        ClientBuilder::new(|hc_client| ${clientRustName} { hc_client }).with_derived_auth_service_name(${quote(derivedAuthServiceName)})`);
  } else {
    lines.push(`        ClientBuilder::new(|hc_client| ${clientRustName} { hc_client })`);
  }
  lines.push(`    }`);
  lines.push(`    /// Alias for [\`Self::new_builder\`].`);
  lines.push(`    pub fn builder() -> ClientBuilder<${clientRustName}> { Self::new_builder() }`);
  lines.push(`    /// Wrap an existing [\`HcClient\`].`);
  lines.push(`    pub fn from_hc_client(hc_client: HcClient) -> Self { Self { hc_client } }`);
  lines.push(`    /// Access the underlying [\`HcClient\`].`);
  lines.push(`    pub fn hc_client(&self) -> &HcClient { &self.hc_client }`);
  lines.push('');

  const usedMethodNames = new Set(['new_builder', 'builder', 'from_hc_client', 'hc_client']);

  // Preserve the order of API methods in the TypeScript source.
  const apiMethods = [];
  for (const member of clientClass.members) {
    if (!ts.isMethodDeclaration(member)) continue;
    const name = member.name.getText(sf);
    if (['constructor', 'getPath', 'getEndpoint', 'newBuilder'].includes(name)) continue;
    apiMethods.push(member);
  }

  for (const member of apiMethods) {
    const name = member.name.getText(sf);
    const methodText = member.getText(sf);
    const bodyText = member.body?.getText(sf) || '';
    // Some client files contain model-like base classes with methods (not API methods).
    if (!bodyText.includes('hcClient.sendRequest') && !bodyText.includes('ParamCreater()')) {
      ctx.warnings.push(`${path.relative(NODE_ROOT, clientFile)}: skipping non-API method ${name}`);
      continue;
    }
    const info = methods.get(name);
    if (!info) {
      ctx.errors.push(`${path.relative(NODE_ROOT, clientFile)}: no ParamCreater entry for ${name}`);
      continue;
    }
    if (!info.method || !info.url) {
      ctx.errors.push(`${path.relative(NODE_ROOT, clientFile)}: missing method/url for ${name}`);
      continue;
    }
    const requestType = member.parameters[0]?.type?.getText(sf) || null;
    const returnTypeText = member.type?.getText(sf) || '';
    const responseType = returnTypeText.replace(/^Promise<|>$/g, '').trim();
    const requestClass = requestType ? ctx.classes.get(requestType) : null;
    const responseClass = responseType ? ctx.classes.get(responseType) : null;
    if (!requestClass) {
      ctx.errors.push(`${path.relative(NODE_ROOT, clientFile)}:${name}: unknown request type ${requestType}`);
      continue;
    }
    if (!responseClass) {
      ctx.errors.push(`${path.relative(NODE_ROOT, clientFile)}:${name}: unknown response type ${responseType}`);
      continue;
    }
    if (!responseClass.isResponse) {
      ctx.errors.push(`${path.relative(NODE_ROOT, clientFile)}:${name}: response ${responseType} does not extend SdkResponse`);
      continue;
    }
    const methodName = rustFnIdent(name, usedMethodNames);
    ctx.stats.methods++;

    // Resolve local variables and collect issues.
    const localVars = new Map(); // ts local -> rust var
    const localTypes = new Map();
    const localPaths = new Map();
    let localIndex = 0;
    for (const [local, pathParts] of info.localMap.entries()) {
      let resolved = resolvePath(ctx, requestClass, pathParts);
      if (!resolved && ensurePath(ctx, requestClass, pathParts)) {
        resolved = resolvePath(ctx, requestClass, pathParts);
      }
      if (!resolved) {
        info.issues.push(`unresolved request path ${local}=${pathParts.join('.')}`);
        continue;
      }
      const rustVar = 'v_' + snakeCase(local) + (localIndex++ ? `_${localIndex}` : '');
      localVars.set(local, rustVar);
      localTypes.set(local, resolved.typeInfo);
      localPaths.set(local, pathParts);
    }
    const requiredSet = new Set(info.required);
    for (const local of info.required) {
      if (!localVars.has(local)) info.issues.push(`required local ${local} not mapped`);
    }
    if (info.bodyKind === 'json' && info.bodyLocal && !localVars.has(info.bodyLocal)) info.issues.push(`body local ${info.bodyLocal} not mapped`);
    for (const q of info.query) if (!localVars.has(q.local)) info.issues.push(`query local ${q.local} not mapped`);
    for (const h of info.headers) if (h.kind === 'local' && !localVars.has(h.name)) info.issues.push(`header local ${h.name} not mapped`);
    for (const f of info.forms) if (!localVars.has(f.local)) info.issues.push(`form local ${f.local} not mapped`);
    for (const p of info.pathParams) if (!localVars.has(p.local)) info.issues.push(`path local ${p.local} not mapped`);

    if (info.issues.length) {
      // Report once per method, then still emit as much as possible; unresolved locals would
      // otherwise produce invalid Rust, so skip the method with a clear generator error.
      ctx.errors.push(`${path.relative(NODE_ROOT, clientFile)}:${name}: ${info.issues.join('; ')}`);
      continue;
    }

    // Build doc comment.
    const summary = (member.jsDoc || []).map(d => d.comment).filter(Boolean).join(' ').replace(/\*\//g, '').slice(0, 200);
    lines.push(`    /// Calls \`${name}\`${summary ? ': ' + summary.replace(/[\r\n]+/g, ' ') : '.'}`);
    lines.push(`    pub async fn ${methodName}(&self, request: super::model::${requestClass.rustName}) -> Result<super::model::${responseClass.rustName}, SdkError> {`);

    // Extract request fields into local variables.
    for (const [local, rustVar] of localVars.entries()) {
      const expr = emitExtraction(local, localPaths.get(local), requestClass.rustName, ctx, requestClass);
      lines.push(`        let ${rustVar} = ${expr};`);
    }
    // Required checks.
    for (const local of info.required) {
      const rustVar = localVars.get(local);
      lines.push(`        let ${rustVar} = ${rustVar}.ok_or_else(|| SdkError::missing_parameter(${quote(local)}))?;`);
    }

    // Query parameters.
    lines.push(`        let mut query_params: Vec<(String, String)> = Vec::new();`);
    for (const q of info.query) {
      const rustVar = localVars.get(q.local);
      lines.push(emitQueryPush(localTypes.get(q.local), q.wire, rustVar, requiredSet.has(q.local)));
    }
    // Headers.
    lines.push(`        let mut headers: std::collections::BTreeMap<String, String> = std::collections::BTreeMap::new();`);
    for (const h of info.headers) {
      if (h.wire.toLowerCase() === 'content-type') continue;
      if (h.kind === 'literal') {
        lines.push(`        headers.insert(${quote(h.wire)}.to_string(), ${quote(h.value)}.to_string());`);
      } else {
        const rustVar = localVars.get(h.name);
        if (!rustVar) continue;
        const typeInfo = localTypes.get(h.name);
        if (!isSimpleParamType(typeInfo)) {
          report.unsupportedParams.push(`${ctx.serviceName}/${versionName}.${name}: header ${h.wire} uses model type ${typeInfo.cat}`);
        }
        lines.push(emitHeaderInsert(typeInfo, h.wire, rustVar, requiredSet.has(h.name), undefined));
      }
    }
    // Path parameters.
    lines.push(`        let mut path_params: Vec<(String, String)> = Vec::new();`);
    for (const p of info.pathParams) {
      const rustVar = localVars.get(p.local);
      const typeInfo = localTypes.get(p.local);
      const simple = isSimpleParamType(typeInfo);
      if (!simple) {
        report.unsupportedParams.push(`${ctx.serviceName}/${versionName}.${name}: path ${p.wire} uses model type ${typeInfo.cat}`);
      }
      if (requiredSet.has(p.local)) {
        const expr = simple
          ? `sdk_core::util::param_to_string(&${rustVar})`
          : `serde_json::to_string(&${rustVar})?`;
        lines.push(`        path_params.push((${quote(p.wire)}.to_string(), ${expr}));`);
      } else {
        const expr = simple
          ? `sdk_core::util::param_to_string(value)`
          : `serde_json::to_string(value)?`;
        lines.push(`        if let Some(value) = ${rustVar}.as_ref() {\n            path_params.push((${quote(p.wire)}.to_string(), ${expr}));\n        }`);
      }
    }

    // Body.
    if (info.bodyKind === 'json') {
      const rustVar = localVars.get(info.bodyLocal);
      if (requiredSet.has(info.bodyLocal)) {
        lines.push(`        let data = Some(RequestBody::Json(serde_json::to_value(&${rustVar})?));`);
      } else {
        lines.push(`        let data = match &${rustVar} {`);
        lines.push(`            Some(body) => Some(RequestBody::Json(serde_json::to_value(body)?)),`);
        lines.push(`            None => Some(RequestBody::Json(serde_json::json!({}))),`);
        lines.push(`        };`);
      }
    } else if (info.bodyKind === 'form') {
      lines.push(`        let mut form_parts: Vec<(String, sdk_core::FormValue)> = Vec::new();`);
      for (const f of info.forms) {
        const rustVar = localVars.get(f.local);
        lines.push(emitFormPush(localTypes.get(f.local), f.wire, rustVar, requiredSet.has(f.local), f.join));
      }
      lines.push(`        let data = Some(RequestBody::Form(form_parts));`);
    } else {
      lines.push(`        let data = None;`);
    }

    const responseHeaders = parseResponseHeaders(memberTextFrom(member)).filter(Boolean);
    lines.push(`        let options = HttpRequestOptions {`);
    lines.push(`            method: ${quote(info.method.toUpperCase())}.to_string(),`);
    lines.push(`            url: ${quote(info.url)}.to_string(),`);
    lines.push(`            content_type: Some(${quote(info.contentType ?? 'application/json')}.to_string()),`);
    lines.push(`            query_params,`);
    lines.push(`            path_params,`);
    lines.push(`            headers,`);
    lines.push(`            data,`);
    lines.push(`            response_headers: vec![${responseHeaders.map(h => `${quote(h)}.to_string()`).join(', ')}],`);
    lines.push(`        };`);
    lines.push(`        self.hc_client.send_request(options).await`);
    lines.push(`    }`);
    lines.push('');
  }
  lines.push(`}`);
  lines.push('');
  return lines.join('\n');
}

function memberTextFrom(member) {
  return member.getText();
}

// ---------------------------------------------------------------------------
// Service generation
// ---------------------------------------------------------------------------
function generateService(service) {
  const srcDir = path.join(SRC_ROOT, service);
  const versionDirs = fs.readdirSync(srcDir, { withFileTypes: true })
    .filter(e => e.isDirectory() && /^v\d+$/.test(e.name)).map(e => e.name)
    .sort((a, b) => Number(a.slice(1)) - Number(b.slice(1)));
  if (!versionDirs.length) {
    globalErrors.push(`${service}: no version directories`);
    return;
  }
  const outDir = path.join(OUT_ROOT, service);
  if (!DRY_RUN) {
    fs.rmSync(outDir, { recursive: true, force: true });
    fs.mkdirSync(path.join(outDir, 'src'), { recursive: true });
  }

  const serviceStats = { service, versions: [], clients: [], methods: 0 };
  const versionModules = [];
  for (const version of versionDirs) {
    const versionSrc = path.join(srcDir, version);
    const ctx = {
      serviceName: service, version, classes: new Map(), classesByRust: new Map(), enums: new Map(),
      usedTypeNames: new Set(), classNameSet: new Set(), unresolved: new Set(), warnings: [],
      errors: [], models: [], stats: report.stats,
    };
    const modelDir = path.join(versionSrc, 'model');
    const modelFiles = fs.existsSync(modelDir)
      ? fs.readdirSync(modelDir, { withFileTypes: true }).filter(e => e.isFile() && e.name.endsWith('.ts')).map(e => path.join(modelDir, e.name)).sort()
      : [];
    // Resolve class names first (so enums can avoid collisions), then enums (so model
    // fields can recognise enum types), then model classes.
    const classNames = new Set();
    for (const file of modelFiles) {
      const text = fs.readFileSync(file, 'utf8');
      const sf = ts.createSourceFile(file, text, ts.ScriptTarget.Latest, true, ts.ScriptKind.TS);
      for (const st of sf.statements) {
        if (ts.isClassDeclaration(st) && st.name) {
          const tsName = st.name.text;
          let rustName = baseTypeName(tsName);
          while (ctx.usedTypeNames.has(rustName)) rustName += '_';
          ctx.usedTypeNames.add(rustName);
          const base = st.heritageClauses?.find(h => h.token === ts.SyntaxKind.ExtendsKeyword)?.types[0]?.expression.getText(sf) || '';
          const cls = { tsName, rustName, file, base, isResponse: base === 'SdkResponse', fields: [], getters: new Map() };
          ctx.classes.set(tsName, cls);
          ctx.classesByRust.set(rustName, cls);
          ctx.classNameSet.add(rustName);
          classNames.add(rustName);
        }
      }
    }
    ctx.classNameSet = classNames;
    for (const file of modelFiles) parseModelFile(file, ctx, true);
    for (const file of modelFiles) parseModelFile(file, ctx, false);
    for (const cls of ctx.classes.values()) ctx.classesByRust.set(cls.rustName, cls);
    for (const e of ctx.enums.values()) ctx.classesByRust.set(e.rustName, e);

    // Region
    const regionFiles = fs.readdirSync(versionSrc, { withFileTypes: true }).filter(e => e.isFile() && /Region\.ts$/.test(e.name)).map(e => path.join(versionSrc, e.name));
    let regionCode = '';
    for (const rf of regionFiles) {
      const code = emitRegion(rf);
      if (code) regionCode += (regionCode ? '\n\n' : '') + code;
    }

    // Clients
    const clientFiles = fs.readdirSync(versionSrc, { withFileTypes: true })
      .filter(e => e.isFile() && e.name.endsWith('Client.ts')).map(e => path.join(versionSrc, e.name)).sort();
    let clientCode = '';
    for (const cf of clientFiles) {
      const code = generateClient(ctx, cf, outDir, version);
      if (code) clientCode += (clientCode ? '\n\n' : '') + code;
    }
    if (ctx.unresolved.size) {
      ctx.warnings.push(`unresolved types: ${[...ctx.unresolved].join(', ')}`);
    }
    for (const issue of ctx.errors) globalErrors.push(issue);
    for (const w of ctx.warnings) report.warnings.push(`${service}/${version}: ${w}`);

    // Write version files.
    const vDir = path.join(outDir, 'src', version);
    if (!DRY_RUN) fs.mkdirSync(vDir, { recursive: true });
    const modelCode = emitModels(ctx);
    writeMaybe(path.join(vDir, 'model.rs'), modelHeader() + modelCode + '\n');
    if (clientCode) {
      const importLine = 'use sdk_core::{ClientBuilder, HcClient, HttpRequestOptions, RequestBody, SdkError};\n\n';
      writeMaybe(path.join(vDir, 'client.rs'), clientHeader() + importLine + clientCode + '\n');
    }
    if (regionCode) {
      writeMaybe(path.join(vDir, 'region.rs'), regionHeader() + regionCode + '\n');
    }
    const modLines = [];
    modLines.push('#![allow(clippy::all, non_camel_case_types, non_snake_case, unused_imports, unused_variables, dead_code, missing_docs)]');
    modLines.push('pub mod model;');
    if (clientCode) { modLines.push('mod client;'); modLines.push('pub use client::*;'); }
    if (regionCode) { modLines.push('mod region;'); modLines.push('pub use region::*;'); }
    modLines.push('pub use model::*;');
    writeMaybe(path.join(vDir, 'mod.rs'), modLines.join('\n') + '\n');
    versionModules.push({ version, hasClient: !!clientCode, clients: clientFiles.map(f => path.basename(f, '.ts')) });
    ctx.stats.versions++;
    ctx.stats.models += ctx.models.length;
    ctx.stats.enums += ctx.enums.size;
    ctx.stats.methods += 0;
    serviceStats.versions.push({ version, models: ctx.models.length, enums: ctx.enums.size, clients: clientFiles.length });
  }

  // Determine default exported version from the package root entry.
  let defaultVersion = versionDirs[0];
  const rootEntry = path.join(srcDir, `huaweicloud-sdk-${service}.ts`);
  if (fs.existsSync(rootEntry)) {
    const text = fs.readFileSync(rootEntry, 'utf8');
    const m = text.match(/export\s+\*\s+from\s+['"]\.\/(v\d+)\/public-api['"]/);
    if (m) defaultVersion = m[1];
  }
  const libLines = [];
  libLines.push('#![allow(clippy::all, non_camel_case_types, non_snake_case, unused_imports, unused_variables, dead_code, missing_docs)]');
  for (const v of versionDirs) libLines.push(`pub mod ${v};`);
  libLines.push(`pub use ${defaultVersion}::*;`);
  writeMaybe(path.join(outDir, 'src', 'lib.rs'), libLines.join('\n') + '\n');

  const description = `Huawei Cloud ${service.toUpperCase()} SDK for Rust`;
  const cargo = `[package]
name = "huaweicloud-sdk-${service}"
version.workspace = true
edition.workspace = true
license.workspace = true
repository.workspace = true
description = ${quote(description)}
keywords = ["huaweicloud", "sdk", "cloud", "api"]
categories = ["api-bindings"]

[dependencies]
sdk_core = { package = "huaweicloud-sdk-core", path = "../../huaweicloud-sdk-core" }
serde = { version = "1", features = ["derive"] }
serde_json = "1"
`;
  writeMaybe(path.join(outDir, 'Cargo.toml'), cargo);
  report.stats.services++;
  report.services.push(serviceStats);
}

function modelHeader() {
  return `// @generated by tools/generate.mjs from huaweicloud-sdk-nodejs-v3. Do not edit by hand.\n#![allow(clippy::all, non_camel_case_types, non_snake_case, unused_imports, unused_variables, dead_code, missing_docs)]\n\n`;
}
function clientHeader() {
  return `// @generated by tools/generate.mjs from huaweicloud-sdk-nodejs-v3. Do not edit by hand.\n#![allow(clippy::all, non_camel_case_types, non_snake_case, unused_imports, unused_variables, unused_mut, dead_code, missing_docs)]\n\n`;
}
function regionHeader() {
  return `// @generated by tools/generate.mjs from huaweicloud-sdk-nodejs-v3. Do not edit by hand.\n#![allow(clippy::all, non_camel_case_types, non_snake_case, unused_imports, unused_variables, dead_code, missing_docs)]\n\n`;
}

// ---------------------------------------------------------------------------
// Workspace root generation
// ---------------------------------------------------------------------------
function emitRoot() {
  if (DRY_RUN) return;
  const services = fs.existsSync(OUT_ROOT)
    ? fs.readdirSync(OUT_ROOT, { withFileTypes: true }).filter(e => e.isDirectory()).map(e => e.name).sort()
    : [];
  const featureNames = services.map(s => s);
  const cargoLines = [];
  cargoLines.push('[workspace]');
  cargoLines.push('members = ["huaweicloud-sdk-core", "services/*"]');
  cargoLines.push('resolver = "2"');
  cargoLines.push('');
  cargoLines.push('[workspace.package]');
  cargoLines.push('version = "3.1.226"');
  cargoLines.push('edition = "2021"');
  cargoLines.push('license = "Apache-2.0"');
  cargoLines.push('repository = "https://github.com/huaweicloud/huaweicloud-sdk-nodejs-v3"');
  cargoLines.push('');
  cargoLines.push('[package]');
  cargoLines.push('name = "huaweicloud-sdk-rust"');
  cargoLines.push('version.workspace = true');
  cargoLines.push('edition.workspace = true');
  cargoLines.push('license.workspace = true');
  cargoLines.push('repository.workspace = true');
  cargoLines.push('description = "Huawei Cloud SDK for Rust"');
  cargoLines.push('keywords = ["huaweicloud", "sdk", "cloud", "api"]');
  cargoLines.push('categories = ["api-bindings"]');
  cargoLines.push('');
  cargoLines.push('[lib]');
  cargoLines.push('path = "src/lib.rs"');
  cargoLines.push('');
  cargoLines.push('[features]');
  cargoLines.push('default = []');
  for (const s of featureNames) cargoLines.push(`${s} = ["dep:huaweicloud-sdk-${s}"]`);
  cargoLines.push(`full = [${featureNames.map(s => `${quote(s)}`).join(', ')}]`);
  cargoLines.push('');
  cargoLines.push('[dependencies]');
  cargoLines.push('huaweicloud-sdk-core = { path = "huaweicloud-sdk-core" }');
  for (const s of featureNames) cargoLines.push(`huaweicloud-sdk-${s} = { path = "services/${s}", optional = true }`);
  cargoLines.push('');
  cargoLines.push('[dev-dependencies]');
  cargoLines.push('tokio = { version = "1", features = ["macros", "rt-multi-thread", "net", "io-util"] }');
  cargoLines.push('');
  fs.writeFileSync(path.join(RUST_ROOT, 'Cargo.toml'), cargoLines.join('\n'), 'utf8');

  const libLines = [];
  libLines.push('#![allow(clippy::all, non_camel_case_types, non_snake_case, unused_imports, unused_variables, dead_code, missing_docs)]');
  libLines.push('//! Huawei Cloud SDK for Rust.');
  libLines.push('//!');
  libLines.push('//! Service crates are re-exported under their service names and are enabled with Cargo');
  libLines.push('//! features, e.g. `huaweicloud-sdk-rust = { features = ["vpc", "ecs"] }`. The `full`');
  libLines.push('//! feature enables every generated service.');
  libLines.push('');
  libLines.push('pub use huaweicloud_sdk_core as core;');
  libLines.push('');
  for (const s of featureNames) {
    const moduleName = s.replace(/-/g, '_');
    const rustModule = RUST_KEYWORDS.has(moduleName) ? 'r#' + moduleName : moduleName;
    libLines.push(`#[cfg(feature = ${quote(s)})]`);
    libLines.push(`pub mod ${rustModule} {`);
    libLines.push(`    pub use huaweicloud_sdk_${s.replace(/-/g, '_')}::*;`);
    libLines.push('}');
  }
  fs.mkdirSync(path.join(RUST_ROOT, 'src'), { recursive: true });
  fs.writeFileSync(path.join(RUST_ROOT, 'src', 'lib.rs'), libLines.join('\n') + '\n', 'utf8');
  const mainPath = path.join(RUST_ROOT, 'src', 'main.rs');
  if (fs.existsSync(mainPath)) fs.rmSync(mainPath);
}

// ---------------------------------------------------------------------------
// Main
// ---------------------------------------------------------------------------
for (const service of selected) {
  try {
    generateService(service);
  } catch (e) {
    globalErrors.push(`${service}: ${e && e.stack ? e.stack : e}`);
  }
}
emitRoot();
report.errors = globalErrors;
fs.writeFileSync(path.join(here, DRY_RUN ? 'generation-report-dry.json' : 'generation-report.json'), JSON.stringify(report, null, 2), 'utf8');
console.log(`generated services: ${selected.length}${DRY_RUN ? ' (dry run)' : ''}`);
console.log(`stats: ${JSON.stringify(report.stats)}`);
console.log(`errors: ${globalErrors.length}, warnings: ${report.warnings.length}`);
if (report.unsupportedParams.length) {
  console.log(`model-typed header/path parameters (${report.unsupportedParams.length}):`);
  for (const p of report.unsupportedParams) console.log('PARAM', p);
}
for (const e of globalErrors.slice(0, 30)) console.log('ERROR', e);
for (const w of report.warnings.slice(0, 10)) console.log('WARN', w);
if (globalErrors.length) process.exitCode = 1;
