import assert from "assert";
import { problems, indentAfter } from "./problems.js";
const kinds = (s) => problems(s).map((p) => `${s.slice(0, p.from).split("\n").length}:${p.what}`).join(" ");
const good = `apiVersion: v1
kind: ConfigMap
metadata: {name: x, labels: {a: "b"}}
data:
  a: |
    foo: [bar
    \tx
    "open
    a: b: c
  b: >-
    text
  c: 'it''s'
  "d e": 1
  url: http://x:80/a#b
  esc: "a\\"b"
  long: "one
    two"
list:
- a: 1
  b: 2
- a: 1
- - x
  - y
- |
  hi
- key: value
  nested:
    x: 1
# c: a: b
---
kind: X
args: ["--a={{ .b }}", '-c', "x: y"]
cmd: echo "hi" && ls
empty:
star: "*"
multi: word one
  word two
base: &a
  x: 1
ref: *a
---
`;
for (const [text, want] of [
  [good, ""], ["", ""], ["\n\n", ""], ["# only a comment\n", ""], ["a: 1\n---\na: 2\n", ""], [good.replace(/\n/g, "\n\n"), null],
  ["foo: [bar\nb: 1\n", "2:syntax"], ["a:\n  b: 1\n c: 2\n", "3:syntax"], ["a:\n\tb: 1\n", "2:tab"], ["a: \"b\nc: 1\n", "1:quote"],
  ["a: b: c\n", "1:colon"], ["a: 1\nfoo\nb: 2\n", "2:syntax"], ["a: {x: 1\n", "1:syntax"], ["a:\n  - x\n  y: 1\n", "3:syntax"],
  ["a: @x\n", "1:syntax"], ["spec:\n  a: 1\n    b: 2\n", "3:syntax"], ["a: 1\nb: 1\n\"a\": 2\n", "3:twice"], ["m: {a: 1, a: 2}\n", "1:twice"],
]) {
  for (const p of problems(text)) assert(p.from >= 0 && p.from <= p.to && p.to <= text.length, JSON.stringify([text, p]));
  if (want !== null) assert.equal(kinds(text), want, text);
}
for (const [line, want] of [
  ["metadata:", 2], ["  labels:", 4], ["- name: x", 2], ["  - name: x", 4], ["  - env:", 6], ["  - - a: 1", 6], ["  run: |", 4], ["  run: >-", 4], ["a: # why", 2],
  ["  name: x", null], ["  - x", null], ["- http://x:80", null], ["# note:", null], ["", null], ["  ", null], ["- {a: 1}", null], ["- \"a: b\"", null], ["\"a b\":", 2],
]) assert.equal(indentAfter(line), want, line);
console.log("ok");
