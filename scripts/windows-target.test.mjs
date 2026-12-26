import { test } from "node:test";
import assert from "node:assert/strict";
import { assertMachine } from "./windows-target.mjs";

test("rejects wrong-architecture and malformed Windows runtime files", () => {
  const pe = Buffer.alloc(128);
  pe.write("MZ");
  pe.writeUInt32LE(80, 0x3c);
  pe.write("PE", 80);
  for (const [arch, machine, other] of [["arm64", 0xaa64, "x64"], ["x64", 0x8664, "arm64"]]) {
    pe.writeUInt16LE(machine, 84);
    assertMachine(pe, arch, "worker.exe");
    assert.throws(() => assertMachine(pe, other, "worker.exe"), /worker.exe/);
  }
  pe.write("XX", 80);
  assert.throws(() => assertMachine(pe, "x64", "broken.dll"), /broken.dll/);
  assert.throws(() => assertMachine(pe.subarray(0, 16), "x64", "truncated.dll"));
});
