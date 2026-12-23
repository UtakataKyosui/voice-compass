// @vitest-environment jsdom
import { render, screen } from "@testing-library/react";
import { expect, test, vi } from "vite-plus/test";
import { ToneControl } from "@/components/tone-control";

test("a value without a unit has no empty parentheses in its label", () => {
  render(
    <ToneControl
      tone={{ low_db: 0, high_db: 0, reverb_wet: 0.05, master_gain_db: -12 }}
      onChange={vi.fn()}
    />,
  );
  expect(screen.getByRole("spinbutton", { name: "reverb の量" })).toBeTruthy();
  expect(screen.getByRole("spinbutton", { name: "音量（dB）" })).toBeTruthy();
});
