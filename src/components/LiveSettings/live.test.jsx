import { describe, expect, it } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import PairBar from "@components/PairBar";
import SaveNotesBar from "@components/SaveNotesBar";
import LiveMixer from "@components/LiveMixer";
import { DEFAULT_MIX, LISTEN, SPEAK } from "@utils/liveCloud";
import LiveSettings from "./index";

describe("live translation controls", () => {
  it("keeps translation gain available while the original is muted", () => {
    const html = renderToStaticMarkup(<LiveMixer mix={{ ...DEFAULT_MIX, only: true }} volume={1.5} />);
    expect(html.match(/type="range"/g)).toHaveLength(2);
    expect(html.match(/<input type="range"[^>]*disabled/g)).toHaveLength(1);
    expect(html).toContain("150%");
    expect(html).toContain('value="0"');
  });
  it("shows which signals reach the virtual microphone", () => {
    const render = (only, volume) => renderToStaticMarkup(
      <LiveMixer outgoing mix={{ ...DEFAULT_MIX, original: 0.15, only }} volume={volume} />
    );
    expect(render(false, 1)).toContain("Lingora Mic");
    expect(render(false, 1)).toContain("15%");
    expect(render(false, 1)).toContain("100%");
    expect(render(true, 1)).not.toContain("15%");
    expect(render(true, 0).match(/aria-valuetext="0%"/g)).toHaveLength(2);
  });
  it.each([LISTEN, SPEAK, "both"])("only adds a shared control for two lanes (%s)", (scope) => {
    for (const running of [false, true]) {
      const html = renderToStaticMarkup(<SaveNotesBar scope={scope} running={running} checked={false} onChange={() => {}} />);
      const actions = (html.match(/<button[^>]*>/g) ?? []).filter((tag) => !tag.includes('role="radio"'));
      expect(actions).toHaveLength(scope === "both" ? 1 : 0);
    }
  });
  it("offers three call directions and selects exactly one", () => {
    const html = renderToStaticMarkup(<SaveNotesBar scope={SPEAK} checked={false} onChange={() => {}} />);
    expect(html.match(/role="radio"/g)).toHaveLength(3);
    expect(html.match(/aria-checked="true"/g)).toHaveLength(1);
  });
  it.each([LISTEN, SPEAK])("groups live audio before devices, subtitles and advanced settings for %s", (direction) => {
    const mixer = <LiveMixer outgoing={direction === SPEAK} mix={DEFAULT_MIX} volume={1} />;
    const html = renderToStaticMarkup(<LiveSettings lane={{ cloud: true, direction, speak: true }} busy
      mix={DEFAULT_MIX} mixer={mixer} devices={<span>DEVICE_ROW</span>} subtitles={<span>SUBTITLE_ROW</span>} />);
    expect(html.match(/type="range"/g)).toHaveLength(2);
    expect(html).not.toMatch(/type="range"[^>]*disabled/);
    expect(html.indexOf('type="range"')).toBeLessThan(html.indexOf("DEVICE_ROW"));
    expect(html.indexOf("DEVICE_ROW")).toBeLessThan(html.indexOf("SUBTITLE_ROW"));
    expect(html.indexOf("SUBTITLE_ROW")).toBeLessThan(html.indexOf("<details"));
    expect(html).toMatch(/<details[^>]*><summary>.*type="password".*<\/details>/);
  });
  it("shows a password field for Gemini without exposing a model name", () => {
    const html = renderToStaticMarkup(<LiveSettings lane={{ cloud: true, direction: SPEAK }} />);
    expect(html).toContain('type="password"');
    expect(html).toContain("Lingora Mic");
    expect(html).not.toContain("gemini-4");
  });
  it("shows all microphone modes and locks the selected one during capture", () => {
    const html = renderToStaticMarkup(<LiveSettings lane={{ cloud: true, direction: SPEAK }} micMode="natural" busy />);
    expect(html).toMatch(/<select[^>]+disabled/);
    expect(html).toContain('value="standard"');
    expect(html).toContain('value="echo"');
    expect(html).toMatch(/value="natural" selected/);
  });
  it("allows a non-local language when only Gemini listens", () => {
    const languages = [{ code: "hi", name: "Hindi", can_listen: false }, { code: "es", name: "Spanish", can_listen: true }];
    const render = (cloud) => renderToStaticMarkup(<PairBar mode="call" lanes={[{ direction: LISTEN, cloud }]}
      languages={languages} pair={{ you: "ES", them: "HI" }} />);
    expect(render(true)).not.toMatch(/<option[^>]*disabled/);
    expect(render(false)).toMatch(/<option[^>]*disabled/);
  });
});
