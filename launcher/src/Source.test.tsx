import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { SourceSelector } from "./Source";

const bridge=vi.hoisted(()=>vi.fn());
vi.mock("@tauri-apps/api/core",()=>({invoke:bridge}));
vi.mock("@tauri-apps/api/event",()=>({listen:async()=>()=>{}}));

describe("course source",()=>{
  let selected={nas:true,address:"https://nas.local:15173",configured:true,pinned:true};
  beforeEach(()=>{
    vi.stubGlobal("__TAURI_INTERNALS__",{});
    selected={nas:true,address:"https://nas.local:15173",configured:true,pinned:true};
    bridge.mockReset();
    bridge.mockImplementation(async (cmd:string,args?:{nas?:boolean})=>{
      if(cmd==="get_source")return selected;
      if(cmd==="save_source")return selected={...selected,nas:!!args?.nas};
      if(cmd==="connect_nas")return;
      if(cmd==="center_location")return {location:{share:"/fixture",directory:"demo"}};
      if(cmd==="center_plan")return {rows:[]};
      throw new Error(cmd);
    });
  });
  afterEach(()=>{cleanup();vi.unstubAllGlobals()});
  it("opens the selected source without starting a local library or syncing",async()=>{
    render(<SourceSelector><div>本机测试</div></SourceSelector>);
    await screen.findByText("已连接");
    expect(screen.queryByText("本机测试")).toBeNull();
    expect(screen.getByText("默认用电脑转写")).toBeTruthy();
    expect(screen.getByText(/启动器打开时自动连接/)).toBeTruthy();
    expect(bridge.mock.calls.map(([cmd])=>cmd)).toEqual(["get_source","connect_nas"]);
    fireEvent.click(screen.getByText("打开课程库"));
    await waitFor(()=>expect(bridge).toHaveBeenCalledWith("connect_nas",{open:true}));
    expect(bridge.mock.calls.some(([cmd])=>cmd==="start_services"||cmd==="center_plan")).toBe(false);
    fireEvent.click(screen.getByRole("button",{name:"本机"}));
    await screen.findByText("本机测试");
    expect(selected.nas).toBe(false);
  });
  it("keeps the NAS selected when offline and allows explicit local fallback",async()=>{
    bridge.mockResolvedValueOnce(selected).mockRejectedValueOnce("连接不到 NAS");
    render(<SourceSelector><div>本机测试</div></SourceSelector>);
    await screen.findByText("未连接");
    expect(selected.nas).toBe(true);
    expect(bridge).not.toHaveBeenCalledWith("save_source",expect.anything());
    fireEvent.click(screen.getByText("本机"));
    await screen.findByText("本机测试");
  });
  it("keeps local-only installations independent",async()=>{
    selected.nas=false;selected.configured=false;selected.address="";
    render(<SourceSelector><div>本机测试</div></SourceSelector>);
    await screen.findByText("本机测试");
    expect(bridge.mock.calls.map(([cmd])=>cmd)).toEqual(["get_source"]);
    fireEvent.click(screen.getByText("NAS"));
    await screen.findByText("验证并保存");
    expect(bridge.mock.calls.some(([cmd])=>cmd==="connect_nas")).toBe(false);
  });
});
