import {useEffect,useRef,useState} from 'react';
import jsQR from 'jsqr';
import {quickInvitation} from './sync-model';

export function PairScanner({onResult}:{onResult:(text:string)=>void}){
 const video=useRef<HTMLVideoElement>(null);const callback=useRef(onResult);callback.current=onResult;
 const [error,setError]=useState('');const [attempt,setAttempt]=useState(0);
 useEffect(()=>{
  let active=true;let stream:MediaStream|null=null;let frame=0;let previous=0;let samples=0;
  const stop=()=>{cancelAnimationFrame(frame);stream?.getTracks().forEach(track=>track.stop());if(video.current)video.current.srcObject=null;};
  const canvas=document.createElement('canvas');const context=canvas.getContext('2d',{willReadFrequently:true});
  const read=(now:number)=>{
   if(!active)return;
   const element=video.current;
   if(element&&context&&element.readyState>=2&&element.videoWidth&&now-previous>=95){
    previous=now;
    const full=++samples%4===0;
    // The on-screen guide covers the center. Periodically check the full image for off-center codes.
    const side=Math.floor(Math.min(element.videoWidth,element.videoHeight)*.9);
    const sourceWidth=full?element.videoWidth:side;
    const sourceHeight=full?element.videoHeight:side;
    const scale=Math.min(1,960/Math.max(sourceWidth,sourceHeight));
    const width=Math.round(sourceWidth*scale), height=Math.round(sourceHeight*scale);
    if(canvas.width!==width)canvas.width=width;
    if(canvas.height!==height)canvas.height=height;
    context.drawImage(element,(element.videoWidth-sourceWidth)/2,(element.videoHeight-sourceHeight)/2,
     sourceWidth,sourceHeight,0,0,width,height);
    const pixels=context.getImageData(0,0,width,height);
    const code=jsQR(pixels.data,width,height,{inversionAttempts:'dontInvert'});
    if(code&&quickInvitation(code.data)){active=false;stop();callback.current(code.data);return;}
   }
   frame=requestAnimationFrame(read);
  };
  setError('');void (async()=>{try{
   if(!navigator.mediaDevices?.getUserMedia||!context)throw new Error('CAMERA_UNAVAILABLE');
   const acquired=await navigator.mediaDevices.getUserMedia({audio:false,video:{facingMode:{ideal:'environment'},width:{ideal:1280},height:{ideal:720}}});
   if(!active){acquired.getTracks().forEach(track=>track.stop());return;}
   stream=acquired;if(!video.current){stop();return;}
   const track=acquired.getVideoTracks()[0];
   const capabilities=track?.getCapabilities?.() as MediaTrackCapabilities & {focusMode?:string[]} | undefined;
   if(capabilities?.focusMode?.includes('continuous')){
    void track.applyConstraints({advanced:[{focusMode:'continuous'} as MediaTrackConstraintSet]}).catch(()=>{});
   }
   video.current.srcObject=stream;await video.current.play();
   if(active)frame=requestAnimationFrame(read);
  }catch(reason){if(active){stop();const denied=reason instanceof DOMException&&['NotAllowedError','PermissionDeniedError'].includes(reason.name);setError(denied?'相机未授权。请在系统设置允许相机后重试。':'相机暂时不可用，请检查是否被其他应用占用后重试。');}}})();
  return()=>{active=false;stop();};
 },[attempt]);
 return <section className="camera-scanner" aria-label="实时扫码">
  <p>对准电脑上的二维码，识别后自动连接。</p>
  {error&&<p role="alert" className="inline-error">{error}</p>}
  <div className="camera-view"><video ref={video} autoPlay muted playsInline aria-label="配对扫码预览"/><span className="scan-guide" aria-hidden="true"/></div>
  {error&&<button onClick={()=>setAttempt(value=>value+1)}>重新打开相机</button>}
  <small>画面只在本机识码，不录音、不上传。</small>
 </section>;
}
