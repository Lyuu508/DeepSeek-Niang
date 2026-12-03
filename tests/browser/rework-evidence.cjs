const assert = require('node:assert/strict');
const path = require('node:path');
const fs = require('node:fs');
const { execFileSync } = require('node:child_process');

async function exerciseRework(pageFor, shot, button, output) {
  const { page, errors } = await pageFor('windows', [1203, 882]);
  const send = await button(page,'发送消息').boundingBox();
  const tool = await button(page,'添加附件').boundingBox();
  assert.equal(send.width, send.height);
  assert.equal(send.width, tool.width);
  assert.equal(await page.getByText('发送范围', {exact:true}).count(), 0);
  await page.evaluate(() => {
    const previous = window.__TAURI_INTERNALS__.invoke;
    const calls = [];
    let jpeg;
    let resultId;
    let entries = [];
    window.reworkCalls = calls;
    window.__TAURI_INTERNALS__.invoke = async (command, args) => {
      if (command === 'start_chat') {
        calls.push({command, approved:args.imageConsent, media:args.media, generate:args.generateImage,
          pictures:args.images?.map(image => atob(image.jpeg).slice(0, 3))});
        if (args.images?.[0]) jpeg = args.images[0].jpeg;
        if (args.generateImage) {
          resultId = crypto.randomUUID();
          const userId = crypto.randomUUID();
          const {request_id,conversation_id,text} = args.input;
          const request = {request_id,conversation_id,assistant_id:resultId,user_message_id:userId,is_new:true};
          const shared = {selected:true,revision:1,created_at_ms:Date.now()};
          const user = {...shared,id:userId,role:'user',state:'complete',content:text};
          const message = {...shared,id:resultId,user_message_id:userId,role:'assistant',state:'sending',content:''};
          args.onEvent.onmessage({type:'started',request,user,message});
          args.onEvent.onmessage({type:'finished',request_id,conversation_id,
            message:{...message,revision:2,state:'complete',content:'已生成图片',finish_reason:'image'}});
          return request;
        }
        throw 'SYNTHETIC_FIXTURE_STOPS_CHAT';
      }
      if (command === 'chat_image_ids') return resultId ? [resultId] : [];
      if (command === 'chat_gallery' && args.id === resultId) return [{name:'ComfyUI 生成图片',jpeg}];
      if (command === 'sticker_catalog') {
        if (args.action.kind === 'import') {
          entries = args.action.entries.map((item, id) => ({...item, id: String(id)}));
          calls.push(['import_stickers', entries.map(item => [item.image.name, item.tag])]);
        }
        return { entries, automatic: false };
      }
      return previous(command, args);
    };
  });
  const png = fs.readFileSync(path.resolve(__dirname,'../../crates/companion-chat/src/video_cloud_probe.png'));
  const transfer = await page.evaluateHandle(base => {
    const data = new DataTransfer();
    data.items.add(new File([Uint8Array.from(atob(base), c=>c.charCodeAt(0))], 'fixture.png', {type:'image/png'}));
    return data;
  }, png.toString('base64'));
  await page.locator('.message-scroll').dispatchEvent('drop', {dataTransfer:transfer});
  const gallery = page.locator('.attachment-gallery');
  await gallery.locator('img').waitFor();
  const input = page.locator('#chat-input');
  await input.focus();
  await input.evaluate((element, clipboardData) => element.dispatchEvent(new ClipboardEvent('paste', {
    bubbles: true, cancelable: true, clipboardData,
  })), transfer);
  await gallery.locator('img').nth(1).waitFor();
  assert.equal(await gallery.locator('img').count(),2);
  await gallery.getByRole('button',{name:'移除图片 fixture.png',exact:true}).first().click();
  assert.equal(await gallery.locator('img').count(),1);
  const photoConsent = page.getByRole('checkbox',{name:/让 DeepSeek 看图/});
  assert(!(await photoConsent.isChecked()));
  await photoConsent.check();
  await shot(page,'desktop-chat-image-preview');
  await button(page,'发送消息').click();
  await page.waitForFunction(()=>window.reworkCalls.some(call=>call.command==='start_chat'));
  const imageCall = await page.evaluate(()=>window.reworkCalls.find(call=>call.command==='start_chat'));
  assert.equal(imageCall.approved,true);
  assert.deepEqual(imageCall.pictures,['\xff\xd8\xff']);
  await page.getByRole('alert').filter({hasText:'操作未能完成'}).waitFor();
  await gallery.getByRole('button',{name:'移除图片 fixture.png',exact:true}).click();

  await button(page,'表情包').click();
  const stickerPicker = page.getByRole('region',{name:'本机表情库'});
  const fileChooser = page.waitForEvent('filechooser');
  await stickerPicker.getByRole('button',{name:'导入 dsh-meme 清单与本机图片'}).click();
  await (await fileChooser).setFiles([
    { name:'manifest.json', mimeType:'application/json', buffer:Buffer.from(JSON.stringify({
      id:'fixture', memes:[{url:'https://example.invalid/fixture.png',file:'fixture.png',tag:'happy',caption:'测试表情'}],
    })) },
    {name:'fixture.png', mimeType:'image/png', buffer:png},
  ]);
  await stickerPicker.getByRole('img',{name:'测试表情'}).waitFor();
  assert.deepEqual(await page.evaluate(()=>window.reworkCalls.find(call=>call[0]==='import_stickers')),
    ['import_stickers',[['测试表情','开心']]]);
  await stickerPicker.getByRole('img',{name:'测试表情'}).click();
  await gallery.getByRole('img',{name:'测试表情'}).waitFor();
  await gallery.getByRole('button',{name:'移除图片 测试表情',exact:true}).click();

  const video=path.join(output,'synthetic.webm');
  const clip=path.join(output,'synthetic.mp4');
  execFileSync('ffmpeg',['-loglevel','error','-y','-f','lavfi','-i','color=c=blue:s=64x64:d=0.8',
    '-c:v','libvpx','-pix_fmt','yuv420p',video],{timeout:15000});
  execFileSync('ffmpeg',['-loglevel','error','-y','-f','lavfi','-i','color=c=blue:s=64x64:d=0.8',
    '-c:v','libx264','-pix_fmt','yuv420p',clip],{timeout:15000});
  const clipChooser = page.waitForEvent('filechooser');
  await button(page,'添加视频').click();
  await (await clipChooser).setFiles(clip);
  const videoPermission = () => page.getByRole('checkbox',{name:/允许发送本机抽取的 4 张视频画面/});
  await videoPermission().check();
  await button(page,'移除视频').click();
  const videoChooser = page.waitForEvent('filechooser');
  await button(page,'添加视频').click();
  await (await videoChooser).setFiles(video);
  const consent = videoPermission();
  await consent.waitFor();
  assert(!(await consent.isChecked()));
  await input.fill('画面是什么颜色？');
  assert(await button(page,'发送消息').isDisabled());
  await consent.check();
  await shot(page,'desktop-chat-video-ready');
  await button(page,'发送消息').click();
  await page.waitForFunction(()=>window.reworkCalls.some(call=>call.media?.kind==='video'));
  const videoCall = await page.evaluate(()=>window.reworkCalls.find(call=>call.media?.kind==='video'));
  assert.equal(videoCall.approved,true);
  assert.equal(videoCall.pictures.length,4);
  assert(videoCall.pictures.every(prefix=>prefix==='\xff\xd8\xff'));
  assert.equal(videoCall.media.times_ms.length,4);
  assert(videoCall.media.times_ms.every((time,index,list)=>time>0&&time<videoCall.media.duration_ms&&(index===0||list[index-1]<time)));
  await page.getByRole('alert').filter({hasText:'操作未能完成'}).waitFor();
  await button(page,'移除视频').click();
  await input.fill('画一张海边的星空');
  await button(page,'生成图片').click();
  await page.waitForFunction(()=>window.reworkCalls.some(call=>call.generate===true));
  const generated = page.locator('.message.assistant').filter({hasText:'已生成图片'});
  const rendering = generated.getByRole('img',{name:'ComfyUI 生成图片'});
  await rendering.waitFor();
  assert(await rendering.evaluate(async image=>{await image.decode();return image.naturalWidth>0;}));
  assert.equal(await generated.getByRole('button',{name:'重新生成',exact:true}).count(),0);
  await shot(page,'desktop-chat-generated-image');
  assert.equal(await page.locator('.app').getAttribute('data-page'),'chat');
  assert.deepEqual(errors,[]);
  await page.close();

  const empty = (await pageFor('windows', [1203,882], true)).page;
  const configure = empty.locator('.composer-access');
  await configure.waitFor();
  assert((await configure.boundingBox()).width < (await empty.locator('.composer').boundingBox()).width / 2);
  await shot(empty,'desktop-chat-no-key');
  await configure.click();
  assert(await empty.locator('#setting-api').isVisible());
  await empty.close();

  const narrow = (await pageFor('android',[295,663])).page;
  await button(narrow,'手机设置').click();
  const nav=narrow.getByRole('navigation',{name:'设置分类'});
  for (const [label,id] of [['API 配置','api'],['记忆','memory'],['同步','sync'],['外观','appearance']]) {
    const tab=button(nav,label);
    assert((await tab.boundingBox()).height>=44);
    await tab.click();
    assert.equal(await tab.getAttribute('aria-current'),'location');
    assert(await narrow.locator('#setting-'+id).isVisible());
    assert.equal(await narrow.locator('.settings-workbench-body > [data-setting]:visible').count(),1);
    assert.equal(await narrow.evaluate(()=>document.documentElement.scrollWidth),295);
  }
  await shot(narrow,'phone-settings-295');
  await narrow.close();
  return ['chat drag and paste, image consent and removal','dsh-meme manifest import and local selection',
    'changing videos resets consent; Chromium WebM decode posts four timestamped JPEG frames; explicit drawing IPC',
    'compact API access and circular send control','295px settings navigation and touch targets'];
}

module.exports = { exerciseRework };
