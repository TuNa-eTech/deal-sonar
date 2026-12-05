import React,{useEffect,useState} from "react";
import {api} from "../lib/api";
import {readWorkspace,saveWorkspace} from "../lib/workspace";
import {openSafeSetupUrl} from "../lib/security";
import {evaluateSetup,nextSetupCheck,type SetupCheckId} from "../lib/setupChecks";
import type {Settings,HealthStatus,AiProviderId,ProbeResult} from "../types/ipc";
import { Button, Input, Modal, ModalBody, Select, Textarea } from "./ui";

const STEPS=["Đồng ý","Bạn tìm gì?","Kết nối","Xem thử"];
const TITLES=["Quyền riêng tư và cách vận hành","Bạn muốn tìm cơ hội gì?","Kết nối để kiểm tra trên bài thật","Xem thử trước khi bật"];
const GOAL_EXAMPLES=["Khách cần thuê căn hộ 2PN ở Cầu Giấy dưới 15 triệu/tháng","Chủ nhà cần thợ sửa điều hòa tại Hà Nội","Cá nhân bán xe chính chủ đời từ 2019"];

const CheckIcon=()=><svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="3" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true"><path d="M5 12l5 5 9-10"/></svg>;

/** Illustration of one alert, so the user knows what they are setting up before any real result exists. */
const SampleLead=()=><div className="onboarding-sample">
 <div className="onboarding-sample-tags"><span className="is-heat">8 phút</span><span className="is-ok">Khớp mạnh</span></div>
 <div className="onboarding-sample-title">Bán Vios 2019 số tự động, chính chủ</div>
 <div className="onboarding-sample-meta">Giá <strong>385 triệu</strong> · Cầu Giấy · 0912•••488<br/>Vì sao khớp: đúng hãng, năm, hộp số, giá</div>
 <small>Đây là minh họa. Kết quả thật chỉ có sau khi chọn nguồn và xem thử.</small>
</div>;

export function GoalOnboarding({settings,health,onSettingsUpdated,onComplete,onOpenNotificationSettings}:{settings:Settings;health:HealthStatus|null;onSettingsUpdated:(s:Settings)=>void;onComplete:(open:boolean, goal:string)=>void;onOpenNotificationSettings?:()=>void}){
 // Reopening mid-setup resumes at the step the user was on, not at the beginning.
 const [step,setStep]=useState(()=>{if(!settings.privacy_consent_accepted)return 0;const saved=readWorkspace<number>("onboarding-step",1);return saved>=2&&saved<=3&&readWorkspace<string>("onboarding-goal","").trim()?saved:1;});
 useEffect(()=>{if(step>0)saveWorkspace("onboarding-step",step);},[step]);
 const [consent,setConsent]=useState(false),[goal,setGoal]=useState(()=>readWorkspace<string>("onboarding-goal",""));
 const [provider,setProvider]=useState<AiProviderId>(settings.ai_provider??"claude_cli"),[probes,setProbes]=useState<Record<AiProviderId,ProbeResult>|null>(null),[extension,setExtension]=useState(health?.extension_connected??false),[fb,setFb]=useState(health?.facebook_session==="ok"),[busy,setBusy]=useState(false),[error,setError]=useState(""),[extId,setExtId]=useState("");
 const [liveHealth,setLiveHealth]=useState<HealthStatus|null>(health),[checking,setChecking]=useState<SetupCheckId|null>(null),[probed,setProbed]=useState(false),[checkErrors,setCheckErrors]=useState<Partial<Record<SetupCheckId,string>>>({});
 const check=async()=>{setBusy(true);try{const [chrome,ai]=await Promise.all([api.chromeConnect(extId?{extension_id:extId}:undefined),api.aiProbe()]);setExtension(chrome.extension_connected);setFb(chrome.facebook_session==="ok");setProbes(ai);setProbed(true);setLiveHealth(await api.healthGet());setCheckErrors({});setError("");}catch(e){setError(String(e));}finally{setBusy(false);}};
 // Re-check one connection without disturbing the others, so a fix is confirmed where it was made.
 const recheck=async(id:SetupCheckId)=>{setChecking(id);setCheckErrors(prev=>({...prev,[id]:undefined}));try{if(id==="chrome"||id==="facebook"){const chrome=await api.chromeConnect(extId?{extension_id:extId}:undefined);setExtension(chrome.extension_connected);setFb(chrome.facebook_session==="ok");}if(id==="ai"){setProbes(await api.aiProbe());setProbed(true);}setLiveHealth(await api.healthGet());}catch(e){setCheckErrors(prev=>({...prev,[id]:String(e)}));}finally{setChecking(null);}};
 useEffect(()=>{if(health)setLiveHealth(health);},[health]);
 useEffect(()=>{if(step===2)void check();},[step]);
 const aiReady=Boolean(probes?.[provider]?.installed&&probes?.[provider]?.authenticated);
 const checks=evaluateSetup({health:liveHealth,extension,facebookOk:fb,probe:probes?.[provider]??null,probed});
 const nextCheck=nextSetupCheck(checks);
 const ready=!nextCheck;
 const finish=async(open:boolean)=>{setBusy(true);try{saveWorkspace("onboarding-goal",goal);const updated=await api.settingsSet({onboarding_completed:true,ai_provider:aiReady?provider:null});saveWorkspace("onboarding-step",1);onSettingsUpdated(updated);onComplete(open, goal.trim());}catch(e){setError(String(e));}finally{setBusy(false);}};
 const acceptConsent=()=>{setBusy(true);void api.settingsSet({privacy_consent_accepted:true}).then(s=>{onSettingsUpdated(s);setStep(1);}).catch(e=>setError(String(e))).finally(()=>setBusy(false));};
 const openNotificationSettings=()=>{if(onOpenNotificationSettings){onOpenNotificationSettings();}else{location.hash="settings/notifications";}};
 return <Modal label={step===0?"Đồng ý quyền riêng tư và an toàn":"Hướng dẫn cài đặt lần đầu"} className="goal-onboarding">
  <header className="modal-header onboarding-head">
   <div className="onboarding-brand">
    <svg width="26" height="26" viewBox="0 0 32 32" fill="none" stroke="currentColor" strokeWidth="2.2" strokeLinecap="round" aria-hidden="true"><path d="M16 28a12 12 0 1 1 12-12"/><path d="M16 22a6 6 0 1 1 6-6"/><circle cx="16" cy="16" r="1.6" fill="currentColor"/><path d="M16 16l9-9"/></svg>
    <span>DealSonar</span>
   </div>
   <ol className="onboarding-steps" aria-label="Các bước cài đặt">
    {STEPS.map((label,i)=><li key={label} className={i<step?"is-done":i===step?"is-now":undefined} aria-current={i===step?"step":undefined}><b>{i<step?<CheckIcon/>:i+1}</b>{label}</li>)}
   </ol>
  </header>
  <ModalBody className="onboarding-body">
   <section className="onboarding-main">
    <h2 className="onboarding-title">{TITLES[step]}</h2>
    {step===0&&<>
     <p className="onboarding-lead">DealSonar lưu cơ sở dữ liệu trên máy. Tiện ích chỉ đọc bài trong nhóm bạn chọn; không tự đăng, bình luận hay nhắn tin. Nội dung bài, tên nhóm và tên người đăng cần phân tích có thể được gửi đến nhà cung cấp AI đã chọn. Tin được gửi qua Telegram hoặc webhook khi bạn cấu hình.</p>
     <p>Tự động hóa có rủi ro hạn chế tài khoản Facebook. Quét chỉ hoạt động khi máy, Chrome và ứng dụng đang chạy; hệ thống tạm dừng khi có xác minh hoặc hạn chế. Bạn chịu trách nhiệm về quyền sử dụng dữ liệu và việc liên hệ.</p>
     <label className="onboarding-consent"><input type="checkbox" checked={consent} onChange={e=>setConsent(e.target.checked)}/> Tôi hiểu cách xử lý dữ liệu và rủi ro vận hành.</label>
    </>}
    {step===1&&<>
     <p className="onboarding-lead">Viết như khi dặn một người phụ việc. DealSonar sẽ đọc các group bạn chọn và báo khi có bài khớp.</p>
     <label className="onboarding-field"><span>Mô tả bằng lời của bạn</span><Textarea aria-label="Mục tiêu tìm cơ hội" value={goal} onChange={e=>setGoal(e.target.value)}/></label>
     <div className="onboarding-examples">
      <span className="onboarding-muted">Hoặc bắt đầu từ mẫu</span>
      <div className="onboarding-goals">{GOAL_EXAMPLES.map(text=><Button key={text} className="onboarding-chip" aria-pressed={goal===text} onClick={()=>setGoal(text)}>{text}</Button>)}</div>
     </div>
    </>}
    {step===2&&<>
     <p className="field-hint">Mỗi kết nối được kiểm tra riêng. Sửa lỗi ở đâu thì kiểm tra lại ở đó, rồi làm tiếp mục kế tiếp.</p>
     <ul className="setup-checks">{checks.map(item=><li key={item.id} data-check={item.id} data-state={item.state}>
      <span>{item.label}: {item.detail}</span>
      <Button size="sm" disabled={busy||checking!==null} aria-label={`Kiểm tra ${item.label}`} onClick={()=>void recheck(item.id)}>{checking===item.id?"Đang kiểm tra…":"Kiểm tra"}</Button>
      {item.id==="scanning"&&extension&&liveHealth?.automatic_scanning===false&&<Button size="sm" variant="primary" disabled={busy||checking!==null} onClick={async()=>{setChecking("scanning");setCheckErrors(prev=>({...prev,scanning:undefined}));setError("");try{const updated=await api.chromeSetAutomaticScanning(true);setLiveHealth(updated);}catch(e){setCheckErrors(prev=>({...prev,scanning:String(e)}));}finally{setChecking(null);}}}>Bật quét tự động</Button>}
      {item.state!=="ok"&&<small className="setup-fix">{item.fix}</small>}
      {item.id==="channel"&&item.state!=="ok"&&<Button size="sm" onClick={openNotificationSettings}>Mở cài đặt thông báo</Button>}
      {checkErrors[item.id]&&<small role="alert">{checkErrors[item.id]}</small>}
     </li>)}</ul>
     <p role="status" className="setup-next">{nextCheck?`Tiếp theo: ${nextCheck.label}. ${nextCheck.fix.split("\n")[0]}`:"Các kết nối bắt buộc đã sẵn sàng. Bạn có thể tiếp tục."}</p>
     <div className="onboarding-row">
      <Button disabled={busy} onClick={()=>void check()}>Kiểm tra lại tất cả</Button>
      <Button onClick={()=>openSafeSetupUrl("https://www.facebook.com")}>Mở Facebook trong Chrome</Button>
     </div>
     <label className="onboarding-field"><span>Nhà cung cấp AI</span><Select aria-label="Nhà cung cấp AI" value={provider} onChange={e=>setProvider(e.target.value as AiProviderId)}><option value="claude_cli">Claude Code</option><option value="codex_cli">OpenAI Codex</option><option value="agy_cli">Antigravity</option></Select></label>
     <details className="onboarding-advanced"><summary>Hướng dẫn kết nối nâng cao</summary><p>Cài và đăng nhập CLI AI trên máy, sau đó kiểm tra lại. Với tiện ích tự nạp, mở chrome://extensions để sao chép ID:</p><div className="onboarding-row"><Input aria-label="ID tiện ích" value={extId} onChange={e=>setExtId(e.target.value)}/><Button onClick={()=>void check()}>Ghép nối ID</Button></div><p>Model có thể chỉnh trong Cài đặt sau khi kết nối.</p></details>
    </>}
    {step===3&&<>
     <blockquote>{goal}</blockquote>
     <p className="onboarding-lead">Chọn mẫu phù hợp, xác nhận tiêu chí, chọn nhóm rồi xem kết quả. Hoàn tất thiết lập không có nghĩa đã bật quét tự động.</p>
     <p className={ready?"onboarding-note is-ok":"onboarding-note is-warn"}>{ready?"Các kết nối đã sẵn sàng.":"Một số kết nối chưa sẵn sàng. Bạn vẫn có thể vào ứng dụng hoặc tạo bản nháp Radar trước khi bật quét."}</p>
     <p>Lịch thu thập yêu cầu bật Quét tự động trong tiện ích Chrome.</p>
    </>}
    {error&&<p role="alert" className="onboarding-note is-bad">{error}</p>}
    <footer className="onboarding-actions">
     <Button disabled={step<2||busy} onClick={()=>setStep(s=>s-1)}>Quay lại</Button>
     {step===0?<Button variant="primary" disabled={!consent||busy} onClick={acceptConsent}>Đồng ý và bắt đầu cài đặt</Button>
      :step<3?<Button variant="primary" disabled={!goal.trim()||busy} onClick={()=>{saveWorkspace("onboarding-goal",goal);setStep(s=>s+1);}}>Tiếp tục</Button>
      :<><Button disabled={busy} onClick={()=>void finish(false)}>Vào không gian làm việc</Button><Button variant="primary" disabled={busy} onClick={()=>void finish(true)}>Chọn mẫu & Xem thử nhu cầu</Button></>}
     {step>0&&step<3&&<span className="onboarding-muted">Telegram và webhook có thể kết nối sau trong Cài đặt</span>}
    </footer>
   </section>
   <aside className="onboarding-aside">
    {step===0?<>
     <div className="onboarding-label">Tóm tắt</div>
     <div className="onboarding-check"><i className="is-ok"/>Dữ liệu lưu trên máy của bạn</div>
     <div className="onboarding-check"><i className="is-ok"/>Chỉ đọc bài trong group bạn chọn</div>
     <div className="onboarding-check"><i className="is-ok"/>Không tự đăng, bình luận hay nhắn tin</div>
     <div className="onboarding-check"><i className="is-heat"/>Bài cần phân tích được gửi tới AI bạn chọn</div>
    </>:<>
     <div className="onboarding-label">Bạn sẽ nhận được tin như thế này</div>
     <SampleLead/>
     {step===1&&<>
      <div className="onboarding-label">Bước tiếp: kiểm tra kết nối</div>
      {checks.map(item=><div key={item.id} className="onboarding-check"><i className={item.state==="ok"?"is-ok":item.state==="problem"?"is-heat":undefined}/>{item.label}<span className="onboarding-muted">{item.state==="ok"?"sẵn sàng":item.required?"cần kiểm tra":"tùy chọn"}</span></div>)}
     </>}
    </>}
   </aside>
  </ModalBody>
 </Modal>;
}
