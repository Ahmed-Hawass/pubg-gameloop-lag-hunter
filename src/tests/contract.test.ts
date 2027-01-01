// contract.test.ts - pins src/bridge.ts against the Rust wire contract.
// src-tauri/contract.json is generated from the Rust serializers by
// `npm run contract`; the Rust test keeps that snapshot immutable by hand.
// This test makes sure the TypeScript declarations and invoke names match it,
// so a renamed field, enum value, or command fails before it reaches users.
import { readFileSync } from "node:fs";
import * as path from "node:path";
import { fileURLToPath } from "node:url";
import * as ts from "typescript";
import { describe, expect, it } from "vitest";

interface ContractSnapshot {
  structs: Record<string, string[]>;
  enums: Record<string, (string | null)[]>;
  tagged: Record<string, Record<string, string[]>>;
  commands: string[];
}

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..", "..");
const contract = JSON.parse(
  readFileSync(path.join(root, "src-tauri", "contract.json"), "utf8"),
) as ContractSnapshot;
const sourceText = readFileSync(path.join(root, "src", "bridge.ts"), "utf8");
const sourceFile = ts.createSourceFile(
  "bridge.ts",
  sourceText,
  ts.ScriptTarget.Latest,
  true,
  ts.ScriptKind.TS,
);

const interfaces = new Map<string, string[]>();
const enumLiterals = new Map<string, (string | null)[]>();
const taggedShapes = new Map<string, Record<string, string[]>>();
const invokedCommands = new Set<string>();

function propertyName(name: ts.PropertyName): string | null {
  if (ts.isIdentifier(name) || ts.isStringLiteral(name) || ts.isNumericLiteral(name)) {
    return name.text;
  }
  return null;
}

function literalValue(node: ts.TypeNode): string | null | undefined {
  if (!ts.isLiteralTypeNode(node)) return undefined;
  if (ts.isStringLiteral(node.literal)) return node.literal.text;
  if (node.literal.kind === ts.SyntaxKind.NullKeyword) return null;
  return undefined;
}

function taggedShape(
  node: ts.TypeNode,
): { tag: string; fields: string[] } | null {
  if (!ts.isTypeLiteralNode(node)) return null;
  let tag: string | null = null;
  const fields: string[] = [];
  for (const member of node.members) {
    if (!ts.isPropertySignature(member)) continue;
    const name = propertyName(member.name);
    if (!name) continue;
    if (
      name === "event" &&
      member.type &&
      ts.isLiteralTypeNode(member.type) &&
      ts.isStringLiteral(member.type.literal)
    ) {
      tag = member.type.literal.text;
      continue;
    }
    fields.push(name);
  }
  if (!tag) return null;
  return { tag, fields: fields.sort() };
}

function parseAlias(statement: ts.TypeAliasDeclaration): void {
  const name = statement.name.text;
  const parts = ts.isUnionTypeNode(statement.type) ? [...statement.type.types] : [statement.type];
  const literals: (string | null)[] = [];
  const shape: Record<string, string[]> = {};
  for (const part of parts) {
    const literal = literalValue(part);
    if (literal !== undefined) {
      literals.push(literal);
      continue;
    }
    const tagged = taggedShape(part);
    if (tagged) shape[tagged.tag] = tagged.fields;
  }
  if (literals.length === parts.length) {
    enumLiterals.set(name, literals);
    return;
  }
  if (Object.keys(shape).length === parts.length) {
    taggedShapes.set(name, shape);
  }
}

for (const statement of sourceFile.statements) {
  if (ts.isInterfaceDeclaration(statement)) {
    const fields: string[] = [];
    for (const member of statement.members) {
      if (!ts.isPropertySignature(member)) continue;
      const name = propertyName(member.name);
      if (name) fields.push(name);
    }
    interfaces.set(statement.name.text, fields);
  } else if (ts.isTypeAliasDeclaration(statement)) {
    parseAlias(statement);
  }
}

function collectInvokes(node: ts.Node): void {
  if (
    ts.isCallExpression(node) &&
    ts.isIdentifier(node.expression) &&
    node.expression.text === "invoke"
  ) {
    const first = node.arguments[0];
    if (first && ts.isStringLiteral(first)) invokedCommands.add(first.text);
  }
  ts.forEachChild(node, collectInvokes);
}
collectInvokes(sourceFile);

function sortedValues(values: (string | null)[]): (string | null)[] {
  return [...values].sort((a, b) => String(a).localeCompare(String(b)));
}

function normalizedTagged(
  shape: Record<string, string[]>,
): Record<string, string[]> {
  const normalized: Record<string, string[]> = {};
  for (const key of Object.keys(shape).sort()) {
    normalized[key] = [...shape[key]].sort();
  }
  return normalized;
}

describe("Rust and TypeScript wire contract", () => {
  it("every bridge interface field exists in the Rust serialized shape", () => {
    const problems: string[] = [];
    for (const [name, rustFields] of Object.entries(contract.structs)) {
      const tsFields = interfaces.get(name);
      if (!tsFields) {
        problems.push(`${name}: missing interface in bridge.ts`);
        continue;
      }
      const allowed = new Set(rustFields);
      for (const field of tsFields) {
        if (!allowed.has(field)) {
          problems.push(`${name}.${field}: not serialized by Rust`);
        }
      }
    }
    expect(problems).toEqual([]);
  });

  it("every string enum union matches the Rust values", () => {
    const problems: string[] = [];
    for (const [name, expected] of Object.entries(contract.enums)) {
      const actual = enumLiterals.get(name);
      if (!actual) {
        problems.push(`${name}: missing literal union in bridge.ts`);
        continue;
      }
      if (JSON.stringify(sortedValues(actual)) !== JSON.stringify(sortedValues(expected))) {
        problems.push(
          `${name}: bridge.ts has ${JSON.stringify(sortedValues(actual))}, Rust emits ${JSON.stringify(sortedValues(expected))}`,
        );
      }
    }
    expect(problems).toEqual([]);
  });

  it("every tagged channel event matches its Rust payload", () => {
    const problems: string[] = [];
    for (const [name, expected] of Object.entries(contract.tagged)) {
      const actual = taggedShapes.get(name);
      if (!actual) {
        problems.push(`${name}: missing tagged union in bridge.ts`);
        continue;
      }
      if (
        JSON.stringify(normalizedTagged(actual)) !==
        JSON.stringify(normalizedTagged(expected))
      ) {
        problems.push(`${name}: bridge.ts shape does not match Rust`);
      }
    }
    expect(problems).toEqual([]);
  });

  it("every bridge declaration is covered by the contract snapshot", () => {
    const inputOnly = new Set(["SnapOverlayRect"]);
    const missing: string[] = [];
    for (const name of interfaces.keys()) {
      if (!inputOnly.has(name) && !(name in contract.structs)) {
        missing.push(`struct ${name}`);
      }
    }
    for (const name of enumLiterals.keys()) {
      if (!(name in contract.enums)) missing.push(`enum ${name}`);
    }
    for (const name of taggedShapes.keys()) {
      if (!(name in contract.tagged)) missing.push(`tagged event ${name}`);
    }
    expect(missing).toEqual([]);
  });

  it("every registered Tauri command has a bridge wrapper", () => {
    expect([...invokedCommands].sort()).toEqual([...contract.commands].sort());
  });
});
