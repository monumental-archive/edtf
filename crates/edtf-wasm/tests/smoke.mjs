// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

// Runs the built package as a JavaScript caller loads it. The one argument
// is the path of the package's entry: `mise run test:wasm` gives the package
// built from source, and the release the one installed from the tarball it
// publishes. It holds the exported names, the calls of the README's
// JavaScript example, and an answer and a refusal of each function; what
// they answer in general is the Rust tests' to hold.

import assert from "node:assert/strict";
import { argv } from "node:process";
import { describe, it } from "node:test";
import { pathToFileURL } from "node:url";

const [, , entry] = argv;
const edtf = await import(pathToFileURL(entry).href);

describe("the built package", () => {
  it("exports these functions and no other", () => {
    const functions = Object.keys(edtf).filter(
      (name) => typeof edtf[name] === "function",
    );
    assert.deepEqual(functions, [
      "canonical",
      "isValid",
      "level",
      "normalize",
      "parse",
      "relation",
    ]);
  });

  it("isValid", () => {
    assert.equal(edtf.isValid("2004-06~-11"), true);
    assert.equal(edtf.isValid("1985-02-30"), false);
  });

  it("level", () => {
    assert.equal(edtf.level("2004-06~-11"), 2);
    assert.equal(edtf.level("?1985"), 2);
    assert.equal(edtf.level("1985-02-30"), -1);
  });

  it("canonical", () => {
    assert.equal(edtf.canonical("2004?-06?-11?"), "2004-06-11?");
    assert.equal(edtf.canonical("1985-02-30"), undefined);
  });

  it("parse", () => {
    assert.deepEqual(JSON.parse(edtf.parse("1985-04-12/..")), {
      canonical: "1985-04-12/..",
      level: 1,
      kind: "interval",
      precision: null,
      earliest: "1985-04-12",
      latest: "infinity",
      uncertain: false,
      approximate: false,
      unspecified: false,
    });
    assert.equal(edtf.parse("1985-02-30"), undefined);
  });

  it("relation", () => {
    assert.deepEqual(JSON.parse(edtf.relation("1985", "1986")), {
      before: "definite",
      after: "impossible",
      overlaps: "impossible",
      contains: "impossible",
      within: "impossible",
      equal: "impossible",
    });
    assert.equal(edtf.relation("1985-02-30", "1986"), undefined);
    assert.equal(edtf.relation("1985", "1985-02-30"), undefined);
  });

  it("normalize", () => {
    assert.deepEqual(JSON.parse(edtf.normalize("circa 1920")), {
      kind: "normalized",
      edtf: "1920~",
      level: 1,
      notes: [],
    });
    assert.equal(
      edtf.normalize("circa 1920", '{"language": "tlh"}'),
      undefined,
    );
  });
});
