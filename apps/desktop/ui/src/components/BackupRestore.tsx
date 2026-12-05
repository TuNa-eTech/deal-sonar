import React,{useEffect,useState} from "react";
import {api,isTauriRuntime} from "../lib/api";
import { Button, Input, Select } from "./ui";

/** Stages a restore from a backup file; the swap happens on the next app start. */
export function BackupRestore(){
 const [paths,setPaths]=useState<string[]>([]),[path,setPath]=useState(""),[confirm,setConfirm]=useState(""),[pending,setPending]=useState(false),[busy,setBusy]=useState(false),[message,setMessage]=useState("");
 const load=()=>api.workspaceAction<{paths:string[];pending:boolean}>("backups").then(x=>{setPaths(x.paths);setPending(x.pending);}).catch(e=>setMessage(String(e)));
 useEffect(()=>{void load();},[]);
 const prepare=()=>{setBusy(true);void api.workspaceAction("restore",{path,confirm}).then(()=>{setPending(true);setMessage("Đã kiểm tra và chuẩn bị bản sao. Chọn Thoát DealSonar từ biểu tượng DealSonar trên thanh menu hoặc khay hệ thống, rồi mở lại để khôi phục.");}).catch(e=>setMessage(String(e))).finally(()=>setBusy(false));};
 const cancel=()=>void api.workspaceAction("restore_cancel").then(()=>{setPending(false);setMessage("Đã hủy khôi phục; dữ liệu hiện tại được giữ.");}).catch(e=>setMessage(String(e)));
 return <div className="backup-restore">
  <h4>Khôi phục bản sao lưu</h4>
  <p className="field-hint">Bản hiện tại được tự sao lưu trước khi khôi phục. Token trong kho khoá hệ điều hành không nằm trong bản sao: các kênh gửi được đánh dấu cần kiểm tra lại và hàng đợi gửi cũ không được phát lại.</p>
  {!isTauriRuntime()&&<p className="field-hint">Bản trình duyệt đang mô phỏng thao tác; không khôi phục dữ liệu thật.</p>}
  <div className="backup-restore-pick">
   <label className="settings-field"><span className="field-label">Bản sao trên máy</span><Select value={paths.includes(path)?path:""} onChange={e=>setPath(e.target.value)}><option value="">Chọn bản sao</option>{paths.map(p=><option key={p}>{p}</option>)}</Select></label>
   {isTauriRuntime() && <Button disabled={busy} onClick={() => void api.backupPickFile().then(file => { if (file) setPath(file); }).catch(e => setMessage(String(e)))}>Chọn tệp sao lưu…</Button>}
  </div>
  <label className="settings-field"><span className="field-label">Đường dẫn tệp</span><Input aria-label="Đường dẫn bản sao lưu" value={path} onChange={e=>setPath(e.target.value)}/></label>
  <label className="settings-field"><span className="field-label">Nhập KHOI PHUC để xác nhận thay thế dữ liệu</span><Input aria-label="Xác nhận khôi phục" value={confirm} onChange={e=>setConfirm(e.target.value)}/></label>
  <div className="settings-inline">
   <Button variant="danger" disabled={busy||!path||confirm!=="KHOI PHUC"} onClick={prepare}>Chuẩn bị khôi phục khi mở lại</Button>
   <Button onClick={()=>void load()}>Làm mới</Button>
   {pending&&<Button disabled={busy} onClick={cancel}>Hủy khôi phục đã lên lịch</Button>}
  </div>
  {pending&&<p className="settings-note is-warn">Đang chờ khôi phục. Chọn <strong>Thoát DealSonar</strong> từ thanh menu hoặc khay hệ thống rồi mở lại. Nút đóng chỉ ẩn cửa sổ.</p>}
  {message&&<p role="status">{message}</p>}
 </div>;
}
