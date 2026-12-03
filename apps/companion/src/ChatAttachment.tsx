import { invoke } from '@tauri-apps/api/core';
import { useEffect, useState } from 'react';
import { Icon } from './OceanDesign';

export const MAX_CHAT_IMAGES = 4;
export type ChatImage = { name: string; jpeg: string };
export const attachmentSource = (image: ChatImage) => `data:image/jpeg;base64,${image.jpeg}`;

export async function readChatImage(file: File): Promise<ChatImage> {
  if (!['image/png', 'image/jpeg', 'image/webp'].includes(file.type) || file.size > 8 * 1024 * 1024) throw new Error();
  const bitmap = await createImageBitmap(file);
  try {
    const scale = Math.min(1, 800 / Math.max(bitmap.width, bitmap.height));
    const canvas = document.createElement('canvas');
    canvas.width = Math.max(1, Math.floor(bitmap.width * scale));
    canvas.height = Math.max(1, Math.floor(bitmap.height * scale));
    const context = canvas.getContext('2d');
    if (!context) throw new Error();
    context.fillStyle = '#fff';
    context.fillRect(0, 0, canvas.width, canvas.height);
    context.drawImage(bitmap, 0, 0, canvas.width, canvas.height);
    const jpeg = canvas.toDataURL('image/jpeg', .76).split(',')[1];
    if (!jpeg || jpeg.length > 320 * 1024) throw new Error();
    return { name: [...file.name.replace(/[\p{Cc}]/gu, '')].slice(0, 90).join('') || '图片.jpg', jpeg };
  } finally { bitmap.close(); }
}

export async function readTextAttachment(file: File) {
  if (!/\.(txt|md|csv|json|log|yaml|yml)$/i.test(file.name) || file.size > 12_000) throw new Error();
  const body = new TextDecoder('utf-8', { fatal: true }).decode(await file.arrayBuffer());
  if (!body.trim()) throw new Error();
  const name = [...file.name.replace(/[\p{Cc}]/gu, '')].slice(0, 80).join('');
  return `【文字附件：${name}】\n${body}`;
}

export function ChatImagePreview({conversation,id,openInitially=false,onImageLoad}: {
  conversation:string; id:string; openInitially?:boolean; onImageLoad?:()=>void;
}) {
  const [open,setOpen]=useState(openInitially);
  const [preview,setPreview]=useState<ChatImage[]>();
  useEffect(()=>{
    if(!open)return;
    let current=true;
    void invoke<ChatImage[]>('chat_gallery',{conversationId:conversation,id})
      .then(images=>{if(current)setPreview(images);})
      .catch(()=>{if(current)setPreview([]);});
    return ()=>{current=false;};
  },[conversation,id,open]);
  return <div className="message-attachment">{open
    ? <div className="message-gallery">
      {preview?.map((image,index)=><img key={index} alt={image.name} src={attachmentSource(image)} onLoad={onImageLoad}/>)}
      {preview===undefined&&<small role="status">正在读取本机图片…</small>}
      {preview?.length===0&&<small role="alert">图片无法读取。</small>}
      <button type="button" className="image-close" onClick={()=>{setOpen(false);setPreview(undefined);}}>收起图片</button>
    </div>
    : <button type="button" onClick={()=>setOpen(true)}><Icon name="picture"/>查看本机图片</button>}
  </div>;
}
