import { invoke } from '@tauri-apps/api/core';
import { useEffect, useState } from 'react';
import { Icon } from './OceanDesign';
import { failure, runtimeMode } from './native';

type ImageGenerator = {endpoint:string;checkpoint:string};
const initial:ImageGenerator = {endpoint:'http://127.0.0.1:8188',checkpoint:''};

export function ImageGeneratorSettings() {
  const [settings,setSettings]=useState(initial);
  const [models,setModels]=useState<string[]>([]);
  const [busy,setBusy]=useState(false);
  const [notice,setNotice]=useState('');
  const [problem,setProblem]=useState('');
  const enabled=runtimeMode==='native';

  useEffect(()=>{
    if(!enabled)return;
    let current=true;
    void invoke<ImageGenerator>('image_generator_config',{update:null})
      .then(value=>{if(current)setSettings(value);})
      .catch(error=>{if(current)setProblem(failure(error).message);});
    return ()=>{current=false;};
  },[enabled]);

  async function perform(save:boolean){
    if(busy)return;
    setBusy(true);setNotice('');setProblem('');
    try{
      if(save){
        const result=await invoke<ImageGenerator>('image_generator_config',{update:{
          endpoint:settings.endpoint.trim(),checkpoint:settings.checkpoint.trim(),
        }});
        setSettings(result);
        setNotice('已保存本机生图配置。');
      }else{
        const names=await invoke<string[]>('image_generator_checkpoints',{endpoint:settings.endpoint.trim()});
        setModels(names);
        setNotice(names.length?`找到 ${names.length} 个模型文件，请选择 SDXL 模型。`:'已连接 ComfyUI，请先安装一个 SDXL 模型。');
      }
    }catch(error){setProblem(failure(error).message);}
    finally{setBusy(false);}
  }

  return <section className="settings-card" aria-label="ComfyUI 生图">
    <div className="card-heading"><span className="card-icon"><Icon name="picture"/></span><div>
      <h2>ComfyUI 生图</h2><p>聊天中点击「生成图片」，由 DeepSeek 整理提示词，ComfyUI 绘图。</p></div></div>
    <form onSubmit={event=>{event.preventDefault();void perform(true);}}>
      <div className="two-fields">
        <label>本机或局域网地址<input type="url" value={settings.endpoint} disabled={!enabled||busy} required
          maxLength={180} onChange={event=>{setSettings({...settings,endpoint:event.target.value});setModels([]);}}/></label>
        <label>SDXL 模型文件<input list="comfy-checkpoints" value={settings.checkpoint} disabled={!enabled||busy}
          required maxLength={160} placeholder="例如 sd_xl_base_1.0.safetensors"
          onChange={event=>setSettings({...settings,checkpoint:event.target.value})}/>
          <datalist id="comfy-checkpoints">{models.map(name=><option key={name} value={name}/>)}</datalist>
        </label>
      </div>
      <p className="field-help">电脑可使用本机 ComfyUI。手机请填写运行 ComfyUI 的电脑在可信局域网中的 IP。仅发送绘图提示词。</p>
      <div className="button-row">
        <button className="primary" disabled={!enabled||busy||!settings.checkpoint.trim()}>保存生图配置</button>
        <button type="button" disabled={!enabled||busy} onClick={()=>void perform(false)}>检测连接</button>
      </div>
    </form>
    {notice&&<p role="status">{notice}</p>}
    {problem&&<p className="inline-error" role="alert">{problem}</p>}
  </section>;
}
