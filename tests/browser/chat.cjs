// Explicit UI Mock only. SQLite migration/isolation and restart have real Rust file tests.
const {chromium}=require('playwright');const assert=require('node:assert/strict');const fs=require('node:fs');const path=require('node:path');const {spawn}=require('node:child_process');
const root=path.resolve(__dirname,'../..');const artifact=process.env.COMPANION_TEST_ARTIFACT_DIR||path.join(root,'.cache/ui-tests');const base=process.env.COMPANION_TEST_BASE_URL||'http://127.0.0.1:1431';assert(['localhost','127.0.0.1'].includes(new URL(base).hostname));fs.mkdirSync(artifact,{recursive:true});
let server,browser;const checks=[];async function check(name,action){await action();checks.push(name);}
async function menu(page){const trigger=page.getByRole('button',{name:'打开侧栏',exact:true});if(await trigger.isVisible()&&await trigger.getAttribute('aria-expanded')!=='true')await trigger.click();}
async function settings(page){await menu(page);await page.getByRole('button',{name:'设置',exact:true}).click();}
async function setting(page,name){await page.getByRole('navigation',{name:'设置分类'}).getByRole('button',{name,exact:true}).click();}
async function settingsPage(page,name){await settings(page);await setting(page,name);}
async function personaEditor(page){await menu(page);await page.getByRole('button',{name:'人格管理',exact:true}).click();await page.getByRole('button',{name:'编辑人物设定',exact:true}).click();}
async function companionPage(page){await menu(page);await page.getByRole('navigation',{name:'主要页面'}).getByRole('button',{name:'关系与日常',exact:true}).click();}
async function chatUseCount(page){await companionPage(page);return (await page.locator('.usage-table tbody tr').filter({hasText:'聊天'}).locator('td').nth(1).innerText()).trim();}
async function transcript(page){const button=page.getByRole('button',{name:'聊天记录',exact:true});if(await button.isVisible()&&await button.getAttribute('aria-expanded')==='false')await button.click();}
async function chat(page,showTranscript=true){await menu(page);await page.locator('.persona-list button[aria-current="true"]').click();if(showTranscript)await transcript(page);}
async function switchTo(page,name){await menu(page);await page.locator('.persona-list button').filter({hasText:name}).click();await page.waitForFunction(expected=>document.querySelector('header strong')?.textContent===expected,name);await transcript(page);}
async function configure(page){await settings(page);await setting(page,'API 配置');await page.getByLabel('API Key',{exact:true}).fill('fixture-ui-key-only');await page.getByRole('button',{name:'保存密钥',exact:true}).click();await page.getByText('模拟测试：已更新配置标记，未保存真实凭据。',{exact:true}).waitFor();await page.waitForFunction(()=>document.querySelector('#api-key').value==='');}
(async()=>{
 if(!process.env.COMPANION_TEST_BASE_URL){const vite=path.join(path.dirname(require.resolve('vite/package.json')),'bin/vite.js');server=spawn(process.execPath,[vite,'--host','127.0.0.1','--port',String(new URL(base).port),'--strictPort'],{cwd:path.join(root,'apps/companion'),stdio:'ignore'});}
 for(let i=0;i<80;i++){try{if((await fetch(base)).ok)break;}catch{}await new Promise(r=>setTimeout(r,100));}
 browser=await chromium.launch({headless:true,executablePath:process.env.COMPANION_CHROMIUM_EXECUTABLE||(fs.existsSync('/usr/bin/chromium')?'/usr/bin/chromium':undefined),args:['--no-sandbox']});
 const context=await browser.newContext({viewport:{width:1440,height:1000}});const page=await context.newPage();const errors=[],outbound=[];page.on('pageerror',e=>errors.push(e.message));page.on('request',r=>{if(!r.url().startsWith(base+'/'))outbound.push(r.url());});
 await check('ordinary browser cannot mutate native data or configure a key',async()=>{await page.goto(base,{waitUntil:'networkidle'});assert.equal(await page.locator('.test-build-banner').count(),process.env.VITE_COMPANION_TEST_PACKAGE==='1'?1:0);assert(await page.getByLabel('发送给当前人格的消息').isDisabled());await settings(page);await setting(page,'API 配置');assert(await page.getByLabel('API Key',{exact:true}).isDisabled());});
 await page.goto(base+'/?test=mock',{waitUntil:'networkidle'});
 await check('one default persona, permanent space, and no traditional conversation entry',async()=>{await page.locator('.persona-list button').waitFor();assert.equal(await page.locator('.persona-list button').count(),1);assert.match(await page.locator('.mode-banner').innerText(),/模拟验收模式/);for(const text of ['开启新对话','最近的对话','默认对话'])assert.equal(await page.getByText(text,{exact:true}).count(),0);assert.match(await page.locator('.brand').innerText(),/DeepSeek娘/);assert(!(await page.locator('.avatar').allInnerTexts()).some(x=>x==='DS'));});
 const defaultId=await page.locator('.persona-list button').getAttribute('data-persona-id');
 await check('the built-in persona fills desktop chat with a room and collapsible floating status',async()=>{
  const header=await page.locator('header').boundingBox();assert(header.x===0&&header.width===1440);
  assert.equal(await page.getByRole('button',{name:/新增人格/}).count(),0);
  const list=await page.locator('.persona-list').boundingBox();const center=await page.locator('.chat-main').boundingBox();
  const scene=page.getByRole('region',{name:'聊天角色场景'});
  const room=await scene.boundingBox();
  const composer=await page.locator('.composer').boundingBox();
  assert(list.x+list.width<=center.x);
  assert.deepEqual(room,center);
  assert(composer.y>room.y+room.height*.68&&composer.y+composer.height<room.y+room.height);
  assert.equal(await page.locator('.room-transcript').isVisible(),false);
  const status=page.getByRole('button',{name:'角色状态',exact:true});
  assert.equal(await status.getAttribute('aria-expanded'),'false');
  assert.equal(await page.getByRole('region',{name:'当前人格资料'}).count(),0);
  await status.click();
  const rail=await page.getByRole('region',{name:'当前人格资料'}).boundingBox();
  assert(rail.x>center.x+center.width/2&&rail.x+rail.width<=center.x+center.width);
  assert.deepEqual(await scene.boundingBox(),room);
  await status.press('Escape');
  assert.equal(await status.getAttribute('aria-expanded'),'false');
  assert.equal(await page.locator('.persona-list button').count(),1);
  await page.screenshot({path:path.join(artifact,'desktop-three-pane-ui-fixture.png'),animations:'disabled'});
 });
 await page.screenshot({path:path.join(artifact,'persona-welcome-mock.png'),fullPage:true,animations:'disabled'});
 await check('mock key form clears and does not use browser credential caches',async()=>{await configure(page);assert(!JSON.stringify(await page.evaluate(()=>({...localStorage}))).includes('fixture-ui-key-only'));assert(!(await context.cookies()).some(c=>c.value.includes('fixture-ui-key-only')));});
 await check('persona-specific preferences can be edited',async()=>{await personaEditor(page);await page.getByLabel('如何称呼你').fill('旅人A');await page.getByRole('button',{name:'保存聊天设置',exact:true}).click();await page.getByText('聊天与人设设置已保存，新消息将使用这些设置。',{exact:true}).waitFor();await personaEditor(page);assert.equal(await page.getByLabel('如何称呼你').inputValue(),'旅人A');await chat(page);});
 await check('Chinese streaming stop is durable within the UI fixture',async()=>{const input=page.getByLabel('发送给当前人格的消息');await input.fill('中文停止测试');await input.press('Enter');await page.locator('.message.assistant').filter({hasText:'模拟'}).first().waitFor();await page.getByRole('button',{name:/停止.*生成/}).click();await page.locator('.message.assistant[data-state="interrupted"]').waitFor();assert.equal(await page.locator('.message.user').count(),1);});
 await check('regeneration keeps one user turn and preserves reply variants',async()=>{await page.getByRole('button',{name:/重新生成/}).click();await page.locator('.message.assistant[data-state="complete"]').waitFor();assert.equal(await page.locator('.message.user').count(),1);await page.getByRole('button',{name:/查看历史回复/}).click();assert.equal(await page.locator('.message.assistant').count(),2);await page.getByRole('button',{name:'收起历史回复',exact:true}).click();});
 await check('network failure is labeled simulated and retains input',async()=>{await page.getByLabel('发送给当前人格的消息').fill('触发错误');await page.getByRole('button',{name:'发送消息',exact:true}).click();await page.locator('.message.assistant[data-state="failed"]').waitFor();assert.match(await page.getByRole('alert').innerText(),/模拟测试：网络连接失败/);assert.equal(await page.locator('.message.user').count(),2);await page.getByRole('button',{name:'关闭错误提示',exact:true}).click();});
 await check('memory A is saved under A',async()=>{await settingsPage(page,'记忆');await page.getByLabel('记忆内容').fill('人格A的独立记忆');await page.getByRole('button',{name:'保存记忆',exact:true}).click();await page.locator('.memory').filter({hasText:'人格A的独立记忆'}).waitFor();});
 await check('diary is a separate responsive notebook with calendar and no fake entries',async()=>{
  await page.getByRole('button',{name:'她的日记本',exact:true}).click();
  await page.getByRole('heading',{name:'她的日记本',exact:true}).waitFor();
  await page.getByRole('button',{name:'日历',exact:true}).click();
  assert(await page.getByLabel('日记日期').inputValue());
  assert.equal(await page.locator('.diary-card').count(),0);
  assert(await page.getByRole('button',{name:'请她写一篇',exact:true}).isDisabled());
  await page.screenshot({path:path.join(artifact,'diary-desktop-preview.png'),animations:'disabled'});
 });
 await check('creating persona B automatically creates an empty independent permanent space',async()=>{await page.getByRole('button',{name:'人格管理',exact:true}).click();await page.getByLabel('人格名称',{exact:true}).fill('测试角色B');await page.getByLabel('独立人物设定',{exact:true}).fill('理性，安静，喜欢天文。');await page.getByRole('button',{name:'创建人格并进入聊天',exact:true}).click();await page.waitForFunction(()=>document.querySelector('header strong')?.textContent==='测试角色B');assert.equal(await page.locator('.persona-list button').count(),2);assert.equal(await page.locator('.message.user').count(),0);await personaEditor(page);assert.equal(await page.getByLabel('如何称呼你').inputValue(),'主人');assert.equal(await chatUseCount(page),'0');await chat(page);});
 await check('B cannot see A memory; B memory survives switches independently',async()=>{await settingsPage(page,'记忆');assert.equal(await page.locator('.memory').count(),0);await page.getByLabel('记忆内容').fill('人格B的独立记忆');await page.getByRole('button',{name:'保存记忆',exact:true}).click();await page.locator('.memory').filter({hasText:'人格B的独立记忆'}).waitFor();await switchTo(page,'DeepSeek娘');await settingsPage(page,'记忆');await page.locator('.memory').filter({hasText:'人格A的独立记忆'}).waitFor();assert.equal(await page.getByText('人格B的独立记忆',{exact:true}).count(),0);await chat(page);assert.equal(await page.locator('.message.user').count(),2);assert.equal(await page.locator('.persona-list button[aria-current="true"]').getAttribute('data-persona-id'),defaultId);});
 await check('switching during generation retains reply and usage under its original persona',async()=>{await page.getByLabel('发送给当前人格的消息').fill('生成中切换人格');await page.getByRole('button',{name:'发送消息',exact:true}).click();await page.locator('.message.assistant[data-state="generating"]').waitFor();await switchTo(page,'测试角色B');await page.getByRole('button',{name:'发送消息',exact:true}).waitFor();assert.equal(await page.locator('.message.user').count(),0);assert.equal(await chatUseCount(page),'0');await chat(page);await switchTo(page,'DeepSeek娘');assert.equal(await page.locator('.message.user').count(),3);assert.match((await page.locator('.message.assistant').last().innerText()),/DeepSeek娘/);});
 await check('desktop Shift Enter and IME Enter do not accidentally send',async()=>{const input=page.getByLabel('发送给当前人格的消息');await input.fill('第一行');await input.press('Shift+Enter');await input.type('第二行');assert.equal(await input.inputValue(),'第一行\n第二行');const count=await page.locator('.message.user').count();await input.dispatchEvent('keydown',{key:'Enter',code:'Enter',isComposing:true,bubbles:true});assert.equal(await page.locator('.message.user').count(),count);await input.fill('');});
 await check('theme changes preserve persona and messages',async()=>{await page.getByRole('button',{name:'切换深浅色',exact:true}).click();assert.equal(await page.locator('.app').getAttribute('data-theme'),'dark');assert.equal(await page.locator('.message.user').count(),3);});
 await page.screenshot({path:path.join(artifact,'persona-desktop-mock.png'),fullPage:true,animations:'disabled'});
 await check('no desktop JavaScript errors or external requests',async()=>{assert.deepEqual(errors,[]);assert.deepEqual(outbound,[]);});
 const mobile=await browser.newContext({viewport:{width:390,height:844},isMobile:true,hasTouch:true});const phone=await mobile.newPage();const mobileErrors=[];phone.on('pageerror',e=>mobileErrors.push(e.message));await phone.goto(base+'/?test=mock',{waitUntil:'networkidle'});
 await check('mobile persona menu and Enter newline with tap send',async()=>{await configure(phone);await chat(phone);const input=phone.getByLabel('发送给当前人格的消息');await input.fill('手机输入');await input.press('Enter');assert.equal(await input.inputValue(),'手机输入\n');assert.equal(await phone.locator('.message.user').count(),0);await phone.getByRole('button',{name:'发送消息',exact:true}).click();await phone.locator('.message.assistant[data-state="complete"]').waitFor();assert(await phone.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));assert.deepEqual(mobileErrors,[]);});
 await phone.screenshot({path:path.join(artifact,'persona-mobile-mock.png'),fullPage:true,animations:'disabled'});
 await check('diary fits the Android-sized viewport with touch navigation',async()=>{
  await menu(phone);
  await settingsPage(phone,'记忆');
  await phone.getByRole('button',{name:'她的日记本',exact:true}).click();
  await phone.getByRole('heading',{name:'她的日记本',exact:true}).waitFor();
  assert(await phone.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
  await phone.screenshot({path:path.join(artifact,'diary-mobile-preview.png'),animations:'disabled'});
 });

 await check('a delayed history snapshot cannot overwrite a completed stream after persona switching',async()=>{
  const delayed=await context.newPage();await delayed.goto(base+'/?test=mock&read-delay=1800',{waitUntil:'networkidle'});
  await delayed.waitForFunction(()=>document.querySelector('#chat-input')?.disabled===false);
  await configure(delayed);await chat(delayed);
  await delayed.getByRole('button',{name:'人格管理',exact:true}).click();await delayed.getByLabel('人格名称',{exact:true}).fill('延迟读取B');
  await delayed.getByRole('button',{name:'创建人格并进入聊天',exact:true}).click();await delayed.waitForFunction(()=>document.querySelector('header strong')?.textContent==='延迟读取B');
  await delayed.waitForFunction(()=>document.querySelector('#chat-input')?.disabled===false);
  await switchTo(delayed,'DeepSeek娘');await delayed.waitForFunction(()=>document.querySelector('#chat-input')?.disabled===false);
  await delayed.getByLabel('发送给当前人格的消息').fill('读取与生成并发');await delayed.getByRole('button',{name:'发送消息',exact:true}).click();
  await delayed.locator('.message.assistant[data-state="generating"]').waitFor();await switchTo(delayed,'延迟读取B');await switchTo(delayed,'DeepSeek娘');
  // The read captured a partial reply; the stream completes before that read returns.
  await delayed.waitForFunction(()=>document.querySelector('#chat-input')?.disabled===false);
  await delayed.locator('.message.assistant[data-state="complete"]').waitFor();assert.equal(await delayed.locator('.message.user').count(),1);
  assert.match(await delayed.locator('.message.assistant').innerText(),/不是真实 DeepSeek API。/);await delayed.close();
 });
 await check('sync UI explicitly distinguishes fixtures, private endpoints, and failed pairing',async()=>{
  await settingsPage(page,'同步');
  await page.getByText('本页为 UI 模拟夹具，未验证真实设备发现、配对或同步。',{exact:true}).waitFor();
  const connect=page.getByRole('region',{name:'扫码连接',exact:true});
  assert.equal(await connect.getByRole('button').count(),1);await connect.getByRole('button',{name:'连接手机',exact:true}).click();
  const dialog=page.getByRole('dialog',{name:'用手机扫一扫',exact:true});await dialog.waitFor();
  assert((await dialog.getByAltText('一次性连接二维码').getAttribute('src')).startsWith('data:image/svg+xml,'));
  assert.equal(await page.locator('input[type=file],.sync-panel textarea,.sync-panel input:not([type=checkbox])').count(),0);
  const grant=connect.getByRole('checkbox');
  assert.equal(await grant.count(),1);
  assert.equal(await grant.isChecked(),false);
  assert.equal(await dialog.getByText(/本次也授权分享 API 配置/).count(),0);
  for(const name of ['扫一扫','旧版手机：显示兼容配对码','兼容旧版 / 手动配对'])assert.equal(await page.getByRole('button',{name,exact:true}).count(),0);
  await page.screenshot({path:path.join(artifact,'sync-qr-dialog-mock.png'),fullPage:true,animations:'disabled'});
  await page.keyboard.press('Escape');await dialog.waitFor({state:'detached'});
  await grant.check();
  await connect.getByRole('button',{name:'连接手机',exact:true}).click();
  await dialog.getByText(/本次也授权分享 API 配置/).waitFor();
  await page.keyboard.press('Escape');
  await dialog.waitFor({state:'detached'});
  assert.equal(await grant.isChecked(),false);
  assert.equal(await page.getByText('同步成功',{exact:true}).count(),0);
  assert.equal(await page.locator('.sync-panel>section').last().getAttribute('aria-label'),'本机信息');
  await page.screenshot({path:path.join(artifact,'sync-desktop-mock.png'),fullPage:true,animations:'disabled'});
  await switchTo(page,'DeepSeek娘');assert.equal(await page.locator('.message.user').count(),3);
 });
 await check('mobile sync management stays within the viewport and labels offline use',async()=>{
  await settingsPage(phone,'同步');
  await phone.getByRole('button',{name:'扫一扫',exact:true}).waitFor();
  assert.equal(await phone.getByRole('region',{name:'扫码连接'}).getByRole('button').count(),1);
  assert.equal(await phone.getByRole('button',{name:'连接手机',exact:true}).count(),0);
  assert.equal(await phone.locator('input[type=file],.sync-panel textarea,.sync-panel input').count(),0);
  assert.equal(await phone.locator('.sync-panel>section').last().getAttribute('aria-label'),'本机信息');
  assert(await phone.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));assert.deepEqual(mobileErrors,[]);
  await phone.screenshot({path:path.join(artifact,'sync-mobile-mock.png'),fullPage:true,animations:'disabled'});
 });
 await check('camera denial is explained without claiming a device connected',async()=>{
  await phone.evaluate(()=>{window.__savedCamera=navigator.mediaDevices.getUserMedia.bind(navigator.mediaDevices);navigator.mediaDevices.getUserMedia=async()=>{throw new DOMException('denied','NotAllowedError');};});
  await phone.getByRole('button',{name:'扫一扫',exact:true}).click();
  await phone.getByText('相机未授权。请在系统设置允许相机后重试。',{exact:true}).waitFor();
  assert.equal(await phone.getByText('同步成功',{exact:true}).count(),0);
  await phone.getByRole('button',{name:'关闭扫码',exact:true}).click();
 });
 await check('closing scanner before camera permission resolves stops all late tracks',async()=>{
  await phone.evaluate(()=>{window.__cameraResolvers=[];navigator.mediaDevices.getUserMedia=()=>new Promise(resolve=>window.__cameraResolvers.push(resolve));});
  await phone.getByRole('button',{name:'扫一扫',exact:true}).click();
  await phone.waitForFunction(()=>window.__cameraResolvers.length>0);
  await phone.getByRole('button',{name:'关闭扫码',exact:true}).click();
  await phone.evaluate(()=>{const canvas=document.createElement('canvas');canvas.width=640;canvas.height=480;window.__cameraStreams=window.__cameraResolvers.map(resolve=>{const stream=canvas.captureStream();resolve(stream);return stream;});});
  await phone.waitForFunction(()=>window.__cameraStreams.every(stream=>stream.getTracks().every(track=>track.readyState==='ended')));
  await phone.evaluate(()=>{navigator.mediaDevices.getUserMedia=window.__savedCamera;});
  assert.equal(await phone.getByLabel('实时扫码',{exact:true}).count(),0);assert.deepEqual(mobileErrors,[]);
 });
 await check('live scan decodes an actual Rust QR frame and rejects the fixture backend without fake TLS success',async()=>{
  const qr=JSON.parse(fs.readFileSync(path.join(root,'.cache/phase2-quick-qr.json'),'utf8'));
  await phone.evaluate(async svg=>{
   const image=new Image();image.src='data:image/svg+xml,'+encodeURIComponent(svg);await image.decode();
   const canvas=document.createElement('canvas');canvas.width=774;canvas.height=774;
   const draw=()=>canvas.getContext('2d').drawImage(image,0,0,774,774);draw();
   window.__qrFrameInterval=setInterval(draw,100);window.__qrStreams=[];
   navigator.mediaDevices.getUserMedia=async()=>{const stream=canvas.captureStream(10);window.__qrStreams.push(stream);return stream;};
  },qr.svg);
  await phone.getByRole('button',{name:'扫一扫',exact:true}).click();
  await phone.getByText('二维码已过期或不可用。请在电脑重新点击“连接手机”后再扫。',{exact:true}).waitFor();
  await phone.waitForFunction(()=>window.__qrStreams.length>0&&window.__qrStreams.every(s=>s.getTracks().every(t=>t.readyState==='ended')));
  assert.equal(await phone.getByRole('dialog').count(),0);assert.equal(await phone.getByText('同步成功',{exact:true}).count(),0);
  await phone.evaluate(()=>{clearInterval(window.__qrFrameInterval);navigator.mediaDevices.getUserMedia=window.__savedCamera;});
 });
 await check('phone bottom navigation preserves the chat draft and remains distinct from desktop',async()=>{
  assert.equal(await phone.locator('.app').getAttribute('data-platform'),'android');
  assert.equal(await page.locator('.app').getAttribute('data-platform'),'desktop');
  assert(await phone.getByRole('navigation',{name:'手机主导航'}).isVisible());assert(!(await page.getByRole('navigation',{name:'手机主导航'}).isVisible()));
  await phone.getByRole('button',{name:'手机聊天',exact:true}).click();await phone.getByLabel('发送给当前人格的消息').fill('保留这份手机草稿');
  await phone.getByRole('button',{name:'手机设置',exact:true}).click();await setting(phone,'API 配置');await phone.getByLabel('API Key',{exact:true}).waitFor();
  await phone.getByRole('button',{name:'手机聊天',exact:true}).click();assert.equal(await phone.getByLabel('发送给当前人格的消息').inputValue(),'保留这份手机草稿');
 });
 await check('phone compact viewport and landscape keep composer and navigation inside the usable bounds',async()=>{
  for(const viewport of [{width:390,height:520},{width:844,height:390}]){
   await phone.setViewportSize(viewport);await phone.getByLabel('发送给当前人格的消息').focus();
   const rect=await phone.getByLabel('发送给当前人格的消息').boundingBox();assert(rect.y>=0&&rect.y+rect.height<=viewport.height);
   assert(await phone.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
   const button=await phone.getByRole('button',{name:'手机更多',exact:true}).boundingBox();assert(button.height>=44&&button.y+button.height<=viewport.height);
   assert(!(await phone.getByRole('region',{name:'当前人格资料'}).isVisible()));
  }
  await phone.setViewportSize({width:390,height:844});await phone.getByLabel('发送给当前人格的消息').fill('');
  await phone.screenshot({path:path.join(artifact,'phone-chat-redesign-mock.png'),fullPage:true,animations:'disabled'});
  await settingsPage(phone,'同步');
  await phone.screenshot({path:path.join(artifact,'phone-scan-redesign-mock.png'),fullPage:true,animations:'disabled'});
  assert.deepEqual(mobileErrors,[]);
 });
 await check('companion controls show five dimensions and preserve explicit proactive opt in',async()=>{
  await companionPage(page);await page.getByRole('heading',{name:'我们的关系',exact:true}).waitFor();
  assert.equal(await page.locator('.companion-content').getByRole('progressbar').count(),5);assert(await page.getByRole('progressbar',{name:'好感程度',exact:true}).isVisible());assert.equal(await page.getByLabel('开启主动消息',{exact:true}).isChecked(),false);
  await page.getByLabel('开启主动消息',{exact:true}).check();await page.getByLabel('主动消息最小间隔').fill('180');await page.getByLabel('主动消息每日上限').fill('1');
  await page.getByRole('button',{name:'保存陪伴设置',exact:true}).click();await page.getByText('陪伴设置已保存，配对设备同步后生效。',{exact:true}).waitFor();
  await chat(page);await companionPage(page);assert(await page.getByLabel('开启主动消息',{exact:true}).isChecked());
  assert.equal(await page.getByLabel('主动消息每日上限').inputValue(),'1');assert.match(await page.locator('.companion-content').innerText(),/活动与进度来自已保存的记录/);
  await page.locator('.page-scroll').evaluate(el=>{el.scrollTop=0;});await page.screenshot({path:path.join(artifact,'phase3-companion-desktop-ui-fixture.png'),animations:'disabled'});
 });
 await check('stage4 life panels keep evidence and offline state visible',async()=>{
  assert(await page.getByRole('heading',{name:'正在做什么',exact:true}).isVisible());
  assert(await page.locator('.life-center').getByText('状态过期或离线',{exact:true}).isVisible());
  assert(await page.getByLabel('生活时间轴日期').isVisible());
 });
 await check('stage4 proactive model costs require a separate explicit opt in',async()=>{
  assert.equal(await page.getByLabel('模型生成主动分享',{exact:true}).isChecked(),false);
  await page.getByLabel('主动交流模式').selectOption('quiet');
  await page.getByLabel('每日主动分享Token预算').fill('3000');
  await page.getByRole('button',{name:'保存陪伴设置',exact:true}).click();
  await chat(page);await companionPage(page);
  assert.equal(await page.getByLabel('主动交流模式').inputValue(),'quiet');
  assert.equal(await page.getByLabel('每日主动分享Token预算').inputValue(),'3000');
 });
 await check('stage4 multi-day plan form records the selected persona plan',async()=>{
  await page.getByLabel('生活计划名称').fill('UI模拟三天计划');await page.getByLabel('生活计划天数').fill('3');await page.getByRole('button',{name:'创建多日计划',exact:true}).click();await page.getByText('UI模拟三天计划',{exact:true}).waitFor();assert.match(await page.locator('.life-center').innerText(),/已完成 0\/3 步/);
 });
 await check('stage4 diary date navigation is usable without inventing records',async()=>{
  await page.getByLabel('生活时间轴日期').fill('2026-11-15');
  assert.match(await page.locator('.life-center').innerText(),/这一天还没有记录|尚无日记记录/);
 });
 await check('memory editor retains the record and exposes importance privacy and provenance',async()=>{
  await settingsPage(page,'记忆');const row=page.locator('.memory').filter({hasText:'人格A的独立记忆'});await row.getByRole('button',{name:'编辑',exact:true}).click();
  await page.getByLabel('记忆内容').fill('人格A已修订的重要记忆');await page.getByLabel('标记重要记忆',{exact:true}).check();await page.getByLabel('允许与当前话题相关时用于 DeepSeek 聊天',{exact:true}).check();
  await page.getByRole('button',{name:'保存记忆修订',exact:true}).click();const edited=page.locator('.memory').filter({hasText:'人格A已修订的重要记忆'});await edited.waitFor();
  assert.equal(await page.locator('.memory').count(),1);await edited.getByText('来源与时间',{exact:true}).click();assert.match(await edited.innerText(),/主人手动保存/);assert.match(await edited.innerText(),/允许相关检索后用于聊天/);
  await switchTo(page,'测试角色B');await settingsPage(page,'记忆');assert.equal(await page.getByText('人格A已修订的重要记忆',{exact:true}).count(),0);
 });
 await check('phone companion page stays inside the viewport and retains its chat identity',async()=>{
  await menu(phone);await phone.getByRole('button',{name:'关系与日常',exact:true}).click();await phone.getByRole('heading',{name:'我们的关系',exact:true}).waitFor();assert.equal(await phone.getByRole('progressbar').count(),5);
  assert(await phone.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));await phone.screenshot({path:path.join(artifact,'phase3-companion-phone-ui-fixture.png'),animations:'disabled'});
  await phone.getByRole('button',{name:'手机聊天',exact:true}).click();assert.equal(await phone.locator('.message.user').count(),1);assert.deepEqual(mobileErrors,[]);
 });
 await check('desktop rail shows mood and five relationship meters below status and stays scrollable',async()=>{
  await chat(page);
  const rail=page.getByRole('region',{name:'当前人格资料'});
  assert(await rail.getByRole('progressbar',{name:'当前好感度'}).isVisible());
  for(const label of ['清醒状态','精力','当前活动'])assert(await rail.getByText(label,{exact:true}).isVisible());
  const details=rail.getByRole('region',{name:'心情与关系'});
  assert(await details.getByText('当前心情',{exact:true}).isVisible());
  assert.match(await details.locator('.rail-mood-record').innerText(),/心情强度\s+\d+%[\s\S]*UI 模拟夹具/);
  assert.equal(await details.getByRole('progressbar').count(),5);
  for(const label of ['熟悉','信任','好感','亲密','舒适'])assert(await details.getByRole('progressbar',{name:label+'程度',exact:true}).isVisible());
  assert((await details.boundingBox()).y>(await rail.getByText('当前活动',{exact:true}).boundingBox()).y);
  assert.equal(await rail.getByRole('button').count(),0);
  await page.screenshot({path:path.join(artifact,'desktop-status-controls-ui-fixture.png'),animations:'disabled'});
  const viewport=page.viewportSize();
  await page.setViewportSize({width:1200,height:400});
  await details.getByRole('progressbar',{name:'舒适程度',exact:true}).scrollIntoViewIfNeeded();
  assert(await rail.evaluate(el=>el.scrollTop>0&&el.scrollWidth<=el.clientWidth));
  await page.setViewportSize(viewport);
  assert.equal(await phone.getByRole('region',{name:'心情与关系'}).count(),0);
 });
 await check('persona-only chat options apply the six turn preset',async()=>{
  await personaEditor(page);assert(await page.getByLabel('如何称呼你').isVisible());
  await page.getByRole('button',{name:'节省 Token：近期 6 轮 + 按需找回旧聊',exact:true}).click();assert.equal(await page.getByLabel('最多保留轮数',{exact:true}).inputValue(),'6');
  await page.getByRole('button',{name:'保存聊天设置',exact:true}).click();await page.getByText('聊天与人设设置已保存，新消息将使用这些设置。',{exact:true}).waitFor();
 });
 await check('desktop outlines exist before interaction and hover spreads from the pointer',async()=>{
  const sidebar=page.getByRole('navigation',{name:'主要页面'});const target=sidebar.getByRole('button',{name:'设置',exact:true});
  const rest=await target.evaluate(el=>({border:getComputedStyle(el).borderStyle,width:parseFloat(getComputedStyle(el).borderWidth),opacity:Number(getComputedStyle(el,'::before').opacity)}));
  assert.deepEqual(rest,{border:'solid',width:1,opacity:0});
  await target.hover({position:{x:15,y:12}});
  await page.waitForFunction(()=>Number(getComputedStyle(document.querySelector('.sidebar-bottom button[aria-label=设置]'),'::before').opacity)>.5);
  assert.match(await target.evaluate(el=>el.style.getPropertyValue('--hover-x')),/%$/);
  await target.click();assert.equal(await target.getAttribute('aria-current'),'page');
  const tab=page.getByRole('navigation',{name:'设置分类'}).getByRole('button',{name:'API 配置',exact:true});
  await tab.click();assert.equal(await tab.getAttribute('aria-current'),'location');
  await page.getByRole('heading',{name:'DeepSeek API',exact:true}).waitFor();
  await page.screenshot({path:path.join(artifact,'formal-settings-fixture.png'),animations:'disabled'});
 });
 await check('consolidated desktop and Android settings and media navigation retain independent functions',async()=>{
  for(const surface of [page,phone]){
   await menu(surface);
   const navigation=surface.getByRole('navigation',{name:'主要页面'});
   for(const label of ['视频中心','本地数据','局域网同步'])assert.equal(await navigation.getByRole('button',{name:label,exact:true}).count(),0);
   await settingsPage(surface,'记忆');
   assert.equal(await surface.getByRole('navigation',{name:'设置分类'}).getByRole('button',{name:'聊天与人设',exact:true}).count(),0);
   await surface.getByRole('button',{name:'共同回忆',exact:true}).waitFor();
   assert.equal(await surface.locator('.settings-workbench-body').evaluate(el=>el.scrollWidth<=el.clientWidth),true);
   await surface.screenshot({path:path.join(artifact,surface===page?'desktop-memory-fixture.png':'android-memory-fixture.png'),animations:'disabled'});
   await setting(surface,'语音');
   await surface.getByRole('heading',{name:'火山引擎 · 豆包语音',exact:true}).waitFor();
   await setting(surface,'API 配置');
   await surface.getByRole('heading',{name:'ComfyUI 生图',exact:true}).waitFor();
   await chat(surface);
   if(surface===phone)await surface.getByRole('button',{name:'输入工具',exact:true}).click();
   for(const tool of ['上传图片','添加视频','生成图片'])assert(await surface.getByRole('button',{name:tool,exact:true}).isDisabled());
   assert(await surface.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
  }
  await page.getByRole('navigation',{name:'主要页面'}).getByRole('button',{name:'关于',exact:true}).click();
  assert(await page.getByRole('button',{name:'检查更新',exact:true}).isDisabled());
  assert.deepEqual(outbound,[]);
 });
 await check('UTF-8 chat attachment fills an editable draft without auto sending',async()=>{
  await chat(page);const input=page.getByLabel('发送给当前人格的消息');await input.fill('请读一下');
  const chooser=page.waitForEvent('filechooser');await page.getByRole('button',{name:'添加附件',exact:true}).click();
  await (await chooser).setFiles({name:'notes.txt',mimeType:'text/plain',buffer:Buffer.from('海洋实验记录')});
  await page.waitForFunction(()=>document.querySelector('#chat-input').value.includes('海洋实验记录'));
  assert.match(await input.inputValue(),/请读一下[\s\S]*notes\.txt/);
  assert.equal(await page.getByText('海洋实验记录',{exact:true}).count(),0);
 });
 await check('two quick user messages and two reply bubbles share one generation',async()=>{
  const input=page.getByLabel('发送给当前人格的消息');
  await input.fill('多气泡夹具，今天做了好多图片。');await input.press('Enter');
  await input.fill('还有一些设计没做完。');await input.press('Enter');
  const reply=page.locator('.message.assistant[data-state="complete"]').filter({hasText:'忙了一下午呀'});
  await reply.waitFor();
  const result=page.locator(`.message.assistant[data-message-group="${await reply.getAttribute('data-message-group')}"]`);
  assert.equal(await result.count(),2);
  const user=page.locator('.message.user').filter({hasText:'多气泡夹具'});
  const sent=page.locator(`.message.user[data-message-group="${await user.getAttribute('data-message-group')}"]`);
  assert.equal(await sent.count(),2);
  assert.match(await sent.last().innerText(),/还有一些设计/);
  await page.screenshot({path:path.join(artifact,'memory-chat-bubbles-windows-layout-fixture.png'),animations:'disabled'});
 });
 await check('actual fixture chat can be collected, found, favorited and opened on desktop and phone',async()=>{
  await phone.getByRole('button',{name:'手机聊天',exact:true}).click();
  for(const [display,surface] of [['windows-layout',page],['android-layout',phone]]){
   await transcript(surface);
   const source=surface.locator('.message.user').last();
   const group=await source.getAttribute('data-message-group');
   const term=(await surface.locator(`[data-message-id="${group}"] .bubble`).innerText()).slice(0,8);
   await source.getByRole('button',{name:'收录共同回忆',exact:true}).click();
   await source.getByRole('button',{name:'已收录',exact:true}).waitFor();
   await settingsPage(surface,'记忆');
   await surface.getByRole('button',{name:'共同回忆',exact:true}).click();
   await surface.getByLabel('搜索共同回忆').fill(term);
   const story=surface.locator('.shared-memory-timeline .memory');
   await story.getByRole('button',{name:'收藏',exact:true}).click();
   await story.getByRole('button',{name:'取消收藏',exact:true}).waitFor();
   const heading=story.getByRole('heading');
   assert((await heading.boundingBox()).width >= (await story.boundingBox()).width * .8, 'The memory heading must have the full card width');
   assert(await story.evaluate(card=>card.scrollWidth<=card.clientWidth), 'The memory actions must wrap within the card');
   await story.scrollIntoViewIfNeeded();
   await surface.screenshot({path:path.join(artifact,`shared-memory-${display}-fixture.png`),animations:'disabled'});
   await story.getByRole('button',{name:'查看来源聊天',exact:true}).click();
   const target=surface.locator(`[data-message-id="${group}"][data-source-highlight="true"]`);
   await target.waitFor();assert(await target.evaluate(el=>document.activeElement===el));
  }
 });
 await check('virtual sleep and the date timeline render on desktop and mobile UI fixtures',async()=>{
  for(const [surface,display] of [[page,'desktop'],[phone,'android']]){
   await surface.goto(base+'/?test=mock&scenario=rhythm',{waitUntil:'networkidle'});
   if(display==='android'){
    await menu(surface);
    await surface.getByRole('button',{name:'关系与日常',exact:true}).click();
   }else{
    await companionPage(surface);
   }
   const rhythm=surface.getByRole('region',{name:'虚拟生物钟',exact:true});
   await rhythm.getByRole('heading',{name:'虚拟睡眠',exact:true}).waitFor();
   assert.match(await rhythm.innerText(),/13:10/);
   await rhythm.scrollIntoViewIfNeeded();
   await surface.screenshot({path:path.join(artifact,`life-rhythm-${display}-ui-fixture.png`),animations:'disabled'});
   const timeline=surface.getByRole('region',{name:'生活时间轴',exact:true});
   await timeline.getByRole('button',{name:'昨天',exact:true}).click();
   await timeline.getByText('这一天还没有记录。',{exact:true}).waitFor();
   await timeline.getByRole('button',{name:'今天',exact:true}).click();
   await timeline.locator('summary').filter({hasText:'UI 夹具 · 进入虚拟睡眠'}).waitFor();
   assert(await surface.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
   await timeline.scrollIntoViewIfNeeded();
   await surface.screenshot({path:path.join(artifact,`life-timeline-${display}-ui-fixture.png`),animations:'disabled'});
  }
 });
 await check('the desktop actor stays at the desk for a deferred note and returns to the center for the streamed reply',async()=>{
  await page.clock.install();
  await page.goto(base+'/?test=mock&scenario=scene-study',{waitUntil:'networkidle'});
  await configure(page);
  await chat(page,false);
  const stage=page.getByRole('region',{name:'聊天角色场景'}).locator('.life-scene-stage');
  const input=page.getByLabel('发送给当前人格的消息');
  const reply=stage.getByRole('button',{name:'查看角色回复原文'});
  assert.equal(await stage.getAttribute('data-location'),'desk');
  await stage.locator('img[src$="/reading.webp"]').first().waitFor();
  assert.equal(await stage.getAttribute('data-light'),'day');
  await page.screenshot({path:path.join(artifact,'living-scene-desktop-study-fixture.png'),animations:'disabled'});
  await input.fill('等你学完，聊聊海洋');
  await page.getByRole('button',{name:'忙完再发',exact:true}).click();
  await page.locator('.deferred-note').getByText(/待发留言/).waitFor();
  await page.clock.fastForward(2000);
  assert.equal(await page.locator('.message.user').count(),0);
  assert.equal(await reply.count(),0);
  assert.equal(await stage.getAttribute('data-location'),'desk');
  await page.getByRole('button',{name:'立即发送',exact:true}).click();
  await reply.waitFor();
  assert.equal(await stage.getAttribute('data-location'),'middle');
  assert.equal(await reply.evaluate(el=>getComputedStyle(el).position),'absolute');
  await page.locator('.message.assistant[data-state=complete]').waitFor({state:'attached'});
  assert.equal(await reply.innerText(),await page.locator('.message.assistant .bubble').last().textContent());
  await page.screenshot({path:path.join(artifact,'living-scene-desktop-reply-fixture.png'),animations:'disabled'});
  await reply.click();
  assert.equal(await page.locator('.message.assistant[data-source-highlight=true]').count(),1);
  await page.clock.fastForward(10100);
  assert.equal(await stage.getAttribute('data-location'),'desk');
  assert.equal(await reply.count(),0);

  await input.fill('有空时看看这条留言');
  await page.getByRole('button',{name:'忙完再发',exact:true}).click();
  await page.getByRole('button',{name:'取回留言',exact:true}).click();
  assert.equal(await input.inputValue(),'有空时看看这条留言');
  await page.getByRole('button',{name:'忙完再发',exact:true}).click();
  await page.clock.fastForward(121000);
  await companionPage(page);
  await page.getByLabel('偏好的下一项活动',{exact:true}).selectOption('read');
  await page.getByRole('button',{name:'保存陪伴设置',exact:true}).click();
  await page.getByText('陪伴设置已保存，配对设备同步后生效。',{exact:true}).waitFor();
  await page.getByRole('region',{name:'生活场景'}).getByText('虚拟阅读',{exact:true}).waitFor();
  await chat(page);
  await page.locator('.message.user').filter({hasText:'有空时看看这条留言'}).waitFor();
  assert.equal(await page.locator('.message.user').count(),2);
  assert.equal(await page.locator('.deferred-note').count(),0);
  await page.locator('.message.assistant[data-state=complete]').nth(1).waitFor();
  const viewport=page.viewportSize();
  await page.setViewportSize({width:840,height:650});
  assert.equal(await page.getByRole('region',{name:'聊天角色场景'}).count(),1);
  assert(await page.locator('.chat-main').getByRole('button',{name:'生活场景',exact:true}).isVisible());
  assert(await page.getByLabel('发送给当前人格的消息').isVisible());
  await page.setViewportSize(viewport);
 });
 await check('Android fills chat with a bedside camera, floating status and a bottom input',async()=>{
  await phone.goto(base+'/?test=mock&scenario=scene-night',{waitUntil:'networkidle'});
  const chatScene=phone.getByRole('region',{name:'聊天角色场景'});
  const stage=chatScene.locator('.life-scene-stage');
  await stage.locator('img[src$="/lying.webp"]').waitFor();
  assert.equal(await stage.getAttribute('data-location'),'bed');
  assert((await stage.locator('.scene-world').boundingBox()).x<0);
  assert.deepEqual(await chatScene.boundingBox(),await phone.locator('.chat-main').boundingBox());
  assert.equal(await phone.locator('.room-transcript').isVisible(),false);
  assert.equal(await stage.getAttribute('data-light'),'night');
  assert.equal(await stage.locator('.life-room-night').evaluate(el=>el.complete&&el.naturalWidth>0),true);
  assert(await phone.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
  await phone.screenshot({path:path.join(artifact,'living-scene-android-night-fixture.png'),animations:'disabled'});
  await phone.emulateMedia({reducedMotion:'reduce'});
  await phone.waitForFunction(()=>!document.querySelector('.chat-character-scene .life-scene-pose')?.getAnimations().length);
  const toggle=phone.getByRole('button',{name:'角色状态',exact:true});
  await toggle.click();
  assert(await phone.getByRole('region',{name:'心情与关系'}).isVisible());
  assert(await stage.isVisible());
  assert(await phone.getByLabel('发送给当前人格的消息').isVisible());
  await toggle.click();
  assert.equal(await phone.getByRole('region',{name:'心情与关系'}).count(),0);
  await chatScene.getByRole('button',{name:'生活场景',exact:true}).click();
  const room=phone.getByRole('region',{name:'生活场景',exact:true});
  await room.getByRole('heading',{name:'生活场景',exact:true}).waitFor();
  assert.match(await room.innerText(),/虚拟睡眠/);
  await room.getByLabel('光线随时段变化').uncheck();
  assert.equal(await room.locator('.life-scene-stage').getAttribute('data-light'),'day');
  await room.getByLabel('角色动效').uncheck();
  await phone.getByRole('button',{name:'手机聊天',exact:true}).click();
  assert.equal(await stage.getAttribute('data-motion'),'off');
  assert.equal(await stage.getAttribute('data-light'),'day');
  await configure(phone);
  await phone.getByRole('button',{name:'手机聊天',exact:true}).click();
  await phone.getByLabel('发送给当前人格的消息').fill('现在想聊两句');
  await phone.getByRole('button',{name:'发送消息',exact:true}).click();
  await stage.getByRole('button',{name:'查看角色回复原文'}).waitFor();
  assert.equal(await stage.getAttribute('data-location'),'middle');
  await phone.locator('.message.assistant[data-state=complete]').waitFor({state:'attached'});
  assert.deepEqual(mobileErrors,[]);
 });
 await check('custom personas keep normal chat bubbles and no character room on desktop and Android',async()=>{
  for(const [surface,tab,display] of [[page,'人格管理','desktop'],[phone,'手机人格','android']]){
   await surface.getByRole('button',{name:tab,exact:true}).click();
   await surface.getByLabel('人格名称',{exact:true}).fill('海边读者');
   await surface.getByRole('button',{name:'创建人格并进入聊天',exact:true}).click();
   await surface.getByRole('heading',{name:'和海边读者，接着聊',exact:true}).waitFor();
   assert.equal(await surface.getByRole('region',{name:'聊天角色场景'}).count(),0);
   assert.equal(await surface.getByRole('button',{name:'角色状态',exact:true}).count(),0);
   await surface.getByLabel('发送给当前人格的消息').fill('用聊天框跟你打个招呼');
   await surface.getByRole('button',{name:'发送消息',exact:true}).click();
   await surface.locator('.message.assistant[data-state=complete] .bubble').waitFor();
   await surface.screenshot({path:path.join(artifact,`living-scene-${display}-custom-chat-fixture.png`),animations:'disabled'});
  }
 });
 assert.deepEqual(errors,[]);
 assert.deepEqual(outbound,[]);
 fs.writeFileSync(path.join(artifact,'results.json'),JSON.stringify({scope:'Explicit UI Mock; no real API, SQLite, file migration or OS credentials; camera lifecycle uses a synthetic browser stream',passed:checks.length,checks,browser:browser.version()},null,2)+'\n');console.log(JSON.stringify({scope:'explicit UI Mock',passed:checks.length,checks}));
})().catch(e=>{console.error(e);process.exitCode=1;}).finally(async()=>{await browser?.close();server?.kill('SIGTERM');});
