// @vitest-environment jsdom
import { cleanup, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vite-plus/test";
import { ErrorNotice } from "@/components/error-notice";

afterEach(() => {
  cleanup();
});

describe("ループになる入出力の案内", () => {
  it("説明と code と、別のデバイスを選ぶ操作を示す", () => {
    render(
      <ErrorNotice
        error={{
          code: "output_loop",
          message: "入力と出力に同じ仮想ループバックデバイスは選べません",
          retryable: false,
          details: null,
        }}
      />,
    );

    const alert = screen.getByRole("alert").textContent;
    expect(alert).toContain("output_loop");
    expect(alert).toContain("別のデバイスを選んでください");
  });
});
