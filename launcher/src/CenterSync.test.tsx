import { describe, it, expect, vi, beforeEach } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { CenterSync, defaults, pick, requestChoices, type Row } from "./CenterSync";
const invoke = vi.hoisted(()=>vi.fn());
vi.mock("@tauri-apps/api/core",()=>({invoke}));
vi.mock("@tauri-apps/api/event",()=>({listen:async()=>()=>{}}));
const row:Row={
  id:"first",title:"复习",album:"代数",bytes:0,revision:"123",ask:true,changed:true,skipped:false,
  parts:{
    info:{action:"down",known:false,muted:false,local:false,remote:true},
    captions:{action:"down",known:false,muted:false,local:false,remote:true},
    video:{action:"down",known:false,muted:true,local:false,remote:true}
  }
};
describe("中心库选择",()=>{
  beforeEach(()=>{
    invoke.mockReset();
    Object.defineProperty(window,"__TAURI_INTERNALS__",{configurable:true,value:{}});
    HTMLDialogElement.prototype.showModal=function(){this.open=true;};
    HTMLDialogElement.prototype.close=function(){this.open=false;};
  });
  it("does nothing without a configured NAS",async()=>{
    invoke.mockResolvedValue(null);
    render(<CenterSync running={false} workspace="/work"/>);
    await waitFor(()=>expect(invoke).toHaveBeenCalledWith("center_location"));
    expect(invoke).toHaveBeenCalledTimes(1);
    expect(screen.queryByRole("dialog")).toBeNull();
  });
  it("keeps ignored parts out of the startup selection, and restores only the requested part",()=>{
    const value=defaults(row);
    expect(value).toEqual({info:"down",captions:"down",video:"ignore"});
    const skip=pick(row,value,"info","ignore");
    expect(requestChoices([row],{first:skip}).first.skip).toBe(true);
    expect(pick(row,skip,"captions","down")).toEqual(value);
    expect(defaults({...row,skipped:true},true).video).toBe("down");
  });
  it("never resolves a conflict or deletion automatically",()=>{
    for(const action of ["removed","conflict"] as const){
      expect(defaults({...row,parts:{...row.parts,info:{...row.parts.info,action}}}).info).toBe("decide");
    }
  });
  it("leaves a declined computer alone until manual sync",async()=>{
    invoke.mockImplementation(async (fn:string)=>{
      if(fn==="center_location")return {location:{share:"/root",directory:"courses"},disabled:true};
      if(fn==="center_plan")return {workspace:"/work",center:"/root/courses",rows:[row],disabled:true};
      if(fn==="center_apply")return {uploaded:0,downloaded:1};
      throw new Error("unexpected command");
    });
    const {rerender}=render(<CenterSync running={false} workspace="/work"/>);
    await waitFor(()=>expect(invoke).toHaveBeenCalledTimes(1));
    rerender(<CenterSync running={true} workspace="/work"/>);
    await waitFor(()=>expect(invoke).toHaveBeenCalledTimes(2));
    expect(invoke.mock.calls.every(([fn])=>fn==="center_location")).toBe(true);
    fireEvent.click(screen.getByText("同步"));
    fireEvent.click(await screen.findByText("同步 1 项"));
    await waitFor(()=>expect(invoke).toHaveBeenCalledWith("center_apply",expect.objectContaining({manual:true,choices:requestChoices([row],{})})));
  });
});
