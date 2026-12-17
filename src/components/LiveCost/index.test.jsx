import { it, expect } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { estimatedUsd, addUsage, LISTEN, SPEAK } from "@utils/liveCloud";
import LiveCost from "./index";

const minute = { input: 16000 * 60, output: 24000 * 60 };

it("prices actual audio duration at each sample rate", () => {
  expect(estimatedUsd()).toBe(0);
  expect(estimatedUsd({ input: minute.input })).toBeCloseTo(0.00525, 8);
  expect(estimatedUsd({ output: minute.output })).toBeCloseTo(0.0315, 8);
  expect(estimatedUsd(minute)).toBeCloseTo(0.03675, 8);
});

it("accumulates batches across reconnects and includes a stopped lane in the total", () => {
  let usage = addUsage({}, LISTEN, { input: minute.input, output: 0 });
  usage = addUsage(usage, SPEAK, minute);
  usage = addUsage(usage, LISTEN, { input: 0, output: minute.output });
  expect(usage[LISTEN]).toEqual(minute);
  const lanes = [{ direction: SPEAK, cloud: true }];
  const render = data => renderToStaticMarkup(<LiveCost usage={data} lanes={lanes} running />);
  expect(render(usage)).toMatch(/0[.,]0735/);
  expect(render(usage).match(/0[.,]0368/g)).toHaveLength(2);
  expect(render({})).toMatch(/0[.,]0000/);
});
