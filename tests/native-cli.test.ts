/** The `.` export around the native program. */
import { trace } from "@agent-ix/ix-trace-ts/vitest";
import { configureRuntimeContext } from "@agent-ix/ix-cli-core";

import { main } from "../src/native-cli";

vi.mock("@agent-ix/ix-cli-core", () => ({
  configureRuntimeContext: vi.fn(),
  maybeOfferUpdate: vi.fn(),
}));

test("the update offer reads either spelling of --config-root", async () => {
  trace("FR-023-AC-11");
  const exitCode = process.exitCode;
  for (const flag of [["--config-root", "/a/b"], ["--config-root=/a/b"]]) {
    vi.mocked(configureRuntimeContext).mockClear();
    await main(["status", "absent", "--state-dir", "/nonexistent", ...flag]);
    expect(configureRuntimeContext).toHaveBeenCalledWith(
      expect.objectContaining({ configRoot: "/a/b" }),
    );
  }
  process.exitCode = exitCode;
});
