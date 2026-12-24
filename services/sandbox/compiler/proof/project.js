// The smallest bundle that fills the world `project` of `contracts/external/tool.wit`: the build of
// sandbox's image compiles it with what it is about to ship, and fails when something is missing.

import { call } from "aikuora:tool/connector@0.2.0";

export function manifest() {
  return "{}";
}

export function run(tool, input) {
  return call(tool, input).body;
}
