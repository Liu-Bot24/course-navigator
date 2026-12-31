import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { AgentPairing } from "./AgentPairing";

const native = vi.hoisted(() => ({invoke: vi.fn(), requested: () => {}}));
vi.mock("@tauri-apps/api/core", () => ({invoke: native.invoke}));
vi.mock("@tauri-apps/api/event", () => ({listen: async (_name: string, f: () => void) => {
  native.requested = f;
  return () => {};
}}));

describe("launcher pairing", () => {
  const applicant = {name: "Fixture Agent", profile: "profile1", code: "BD5F64", seconds: 590};
  const writeText = vi.fn();
  let pending = false;
  let paired = false;
  let invited = false;
  beforeEach(() => {
    pending = paired = invited = false;
    HTMLDialogElement.prototype.showModal = function () {this.open = true};
    HTMLDialogElement.prototype.close = function () {this.open = false};
    vi.stubGlobal("navigator", Object.create(navigator, {clipboard: {value: {writeText}}}));
    native.invoke.mockReset().mockImplementation(async (cmd, args) => {
      if (cmd === "agent_panel") return {
        pending: pending ? [applicant] : [],
        paired: paired ? [{...applicant, approved: "2026-01-02T00:00:00Z", replace: false}] : [],
        inviteSeconds: invited ? 599 : 0,
      };
      if (cmd === "agent_invite") {invited = true; return "fixture invitation"}
      if (cmd === "agent_decide") {pending = false; paired = args.approve; return}
      if (cmd === "agent_revoke") {paired = false; return}
      throw new Error(cmd);
    });
  });
  afterEach(() => {cleanup(); vi.unstubAllGlobals(); vi.clearAllMocks()});
  it("requires a native decision, defaults to missing only, and supports revoke", async () => {
    render(<AgentPairing nas/>);
    fireEvent.click(screen.getByRole("button", {name: "连接 Agent"}));
    fireEvent.click(screen.getByText("复制配对提示词"));
    await waitFor(() => expect(writeText).toHaveBeenCalledWith("fixture invitation"));
    await screen.findByText("再次复制");
    invited = false; pending = true;
    act(() => native.requested());
    await screen.findByText(applicant.code);
    expect(screen.queryByText("再次复制")).toBeNull();
    expect(native.invoke).not.toHaveBeenCalledWith("agent_decide", expect.anything());
    fireEvent.click(screen.getByText("批准连接"));
    await screen.findByText(/只补缺失内容 ·/);
    expect(native.invoke).toHaveBeenCalledWith("agent_decide", {profile: applicant.profile, approve: true, replace: false});
    fireEvent.click(screen.getByText("撤销连接"));
    fireEvent.click(screen.getByText("确认撤销"));
    await waitFor(() => expect(screen.queryByText(applicant.name)).toBeNull());
    expect(native.invoke).toHaveBeenCalledWith("agent_revoke", {profile: applicant.profile});
  });
  it("supports rejection and selectable text if clipboard access is denied", async () => {
    pending = true;
    render(<AgentPairing nas={false}/>);
    fireEvent.click(screen.getByRole("button", {name: "连接 Agent"}));
    fireEvent.click(await screen.findByText("拒绝"));
    await screen.findByText("已拒绝申请。");
    expect(native.invoke).toHaveBeenCalledWith("agent_decide", {profile: applicant.profile, approve: false, replace: false});
    writeText.mockRejectedValueOnce(new Error("denied"));
    fireEvent.click(screen.getByText("复制配对提示词"));
    await screen.findByText(/请复制下方/);
    expect(screen.getByDisplayValue("fixture invitation")).toBeTruthy();
  });
});
