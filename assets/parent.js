'use strict';

const byId = id => document.getElementById(id);
const settings = byId('settings');
const csrf = settings.elements.csrf.value;
const notice = byId('notice');
let dirty = false;
let refreshing = false;
let pendingConfirmation;
let countdown;
let libraryRevision;
let loadingMaterials = false;

function notify(message, error = false) {
  notice.textContent = message;
  notice.hidden = !message;
  notice.classList.toggle('error', error);
  if (message && notice.getBoundingClientRect().bottom < 0) {
    notice.scrollIntoView({block: 'center'});
  }
}

function duration(seconds) {
  return seconds == null ? '—' : Math.floor(seconds / 60) + ' 分 ' + seconds % 60 + ' 秒';
}

function displayStatus(data) {
  const {status, latest, online, receipt, sync} = data;
  if (libraryRevision !== data.library_revision) refreshMaterials(data.library_revision);
  const tasks = {Typing: '答题练习', Video: '看视频', Choice: 'AI 阅读答题', None: '暂无任务'};
  const timing = {playing: '正在计时', idle: '等待游戏进入前台', disabled: '计时已关闭'};
  byId('today').textContent = duration(status.Today);
  byId('round').textContent = duration(status.Round);
  byId('lesson').textContent = online ? tasks[status.Lesson] : '—';
  byId('online').textContent = online ? '在线' : latest ? '离线' : '未连接';
  byId('online').classList.toggle('live', online);
  byId('lastSeen').textContent = latest ? '上次同步 ' + latest : '安装学习端后即可查看游戏用时';
  byId('connectLabel').textContent = latest ? '管理连接' : '连接孩子电脑';
  byId('target').textContent = status.Game || (latest ? '升级学习端可查看程序名' : '连接后显示计时程序');
  byId('timing').textContent = online ? timing[status.Timing] || '' : '';
  byId('receipt').textContent = receipt;
  if (!dirty) byId('sync').textContent = sync;
}

async function refreshMaterials(revision) {
  if (loadingMaterials || upload.ariaBusy === 'true') return;
  loadingMaterials = true;
  try {
    const response = await fetch('/materials', {signal: AbortSignal.timeout(8000)});
    if (!response.ok) return;
    applyUploaded(new DOMParser().parseFromString(await response.text(), 'text/html'));
    libraryRevision = revision;
  } catch {
    notify('素材同步暂时中断，将自动重试。', true);
  } finally { loadingMaterials = false; }
}
async function refresh(manual) {
  if (refreshing || (document.hidden && !manual)) return;
  refreshing = true;
  const button = byId('refresh');
  if (manual) button.disabled = true;
  try {
    const response = await fetch('/status', {signal: AbortSignal.timeout(8000)});
    if (!response.ok) throw new Error();
    displayStatus(await response.json());
    button.querySelector('span').textContent = manual ? '已刷新' : '刷新状态';
    if (manual) setTimeout(() => button.querySelector('span').textContent = '刷新状态', 1300);
  } catch {
    byId('online').classList.remove('live');
    byId('online').textContent = '连接中断';
    byId('timing').textContent = '';
    if (manual) notify('无法读取设备状态，请检查家长后台连接。', true);
  } finally {
    refreshing = false;
    button.disabled = false;
  }
}

byId('refresh').onclick = () => refresh(true);
setInterval(() => refresh(false), 5000);
refresh(false);

function updateMode() {
  const mode = settings.elements.mode.value;
  if (settings.elements.subject && settings.elements.subject.value === 'WorkBuddy' && byId('bank')) {
    byId('bank').value = '';
  }
  byId('bankField').hidden = mode === 'Video';
  byId('practice').closest('.number').hidden = mode === 'Video';
  byId('tasksField').hidden=mode!=='Alternating';
  const videoTask=mode==='Video' || mode==='Alternating' && !!settings.querySelector('[name="tasks"][value="Video"]:checked');
  byId('videosField').hidden=!videoTask;
  byId('publishHint').textContent = mode === 'Alternating'
    ? '按勾选项目的显示顺序，逐轮安排学习。' : '发布后，学习端联网时自动同步。';
}

function markChanged() {
  dirty = true;
  byId('sync').textContent = '待发布';
  updateMode();
}
settings.addEventListener('input', markChanged);
settings.addEventListener('click', event => {
  const button = event.target.closest('[data-move]');
  if (!button) return;
  const row = button.closest('.chapter-row');
  const direction = Number(button.dataset.move);
  const neighbor = direction < 0 ? row.previousElementSibling : row.nextElementSibling;
  if (!neighbor) return;
  // DOM 顺序决定发布的章节顺序，上传刷新时也沿用当前编辑顺序。
  if (direction < 0) neighbor.before(row);
  else neighbor.after(row);
  markChanged();
});
updateMode();

for (const button of document.querySelectorAll('[data-step]')) {
  button.onclick = () => {
    const field = button.parentElement.querySelector('input');
    const next = Number(field.value) + Number(button.dataset.step);
    field.value = Math.max(Number(field.min), Math.min(Number(field.max), next));
    markChanged();
  };
}

function openDialog(dialog) {
  for (const opened of document.querySelectorAll('dialog[open]')) opened.close();
  dialog.showModal();
}
for (const button of document.querySelectorAll('[data-dialog]')) {
  button.onclick = () => openDialog(byId(button.dataset.dialog));
}
for (const button of document.querySelectorAll('button.close')) {
  button.onclick = () => button.closest('dialog').close();
}

function confirmAction(text, action) {
  byId('question').textContent = text;
  pendingConfirmation = action;
  openDialog(byId('confirm'));
}
byId('accept').onclick = () => {
  byId('confirm').close();
  pendingConfirmation();
};
byId('renew').onsubmit = event => {
  event.preventDefault();
  confirmAction('撤销后，旧设备无法继续同步。新设备需要重新配对。确定撤销吗？',
    () => byId('renew').submit());
};

byId('issue').onclick = async () => {
  const button = byId('issue');
  button.disabled = true;
  clearInterval(countdown);
  byId('pairDigits').textContent = '•••• ••••';
  try {
    const response = await fetch('/pair-code', {
      method: 'POST', body: new URLSearchParams({csrf}), signal: AbortSignal.timeout(10000)
    });
    if (!response.ok) throw new Error();
    const {code, seconds} = await response.json();
    byId('pairDigits').textContent = code.slice(0, 4) + ' ' + code.slice(4);
    button.textContent = '重新生成';
    const expires = Date.now() + seconds * 1000;
    function remaining() {
      const sec = Math.ceil((expires - Date.now()) / 1000);
      if (sec <= 0) {
        byId('pairDigits').textContent = '•••• ••••';
        byId('expires').textContent = '配对码已过期，请重新生成。';
        clearInterval(countdown);
        return;
      }
      byId('expires').textContent = '有效时间 ' + Math.floor(sec / 60) + ':' +
        String(sec % 60).padStart(2, '0') + '，仅可使用一次。';
    }
    countdown = setInterval(remaining, 1000);
    remaining();
  } catch {
    byId('expires').textContent = '生成失败，请刷新页面后重试。';
  } finally {
    button.disabled = false;
  }
};

byId('showCode').onclick = () => {
  const field = byId('longCode');
  field.hidden = !field.hidden;
  byId('showCode').textContent = field.hidden ? '显示' : '隐藏';
};
byId('copy').onclick = async () => {
  const field = byId('longCode');
  try {
    await navigator.clipboard.writeText(field.value);
    byId('copy').textContent = '已复制';
  } catch {
    field.hidden = false;
    field.select();
    byId('showCode').textContent = '隐藏';
    byId('copy').textContent = '请按 Ctrl+C 复制';
  }
};
byId('connect').onclose = () => {
  byId('longCode').hidden = true;
  byId('showCode').textContent = '显示';
  byId('copy').textContent = '复制完整配对码';
};

function applyUploaded(fragment) {
      // 上传素材时保留家长正在编辑的学习计划。
      const selectedBank = byId('bank').value;
      const selectedVideos = new Set(new FormData(settings).getAll('video'));
      const chapterOrder = [...settings.querySelectorAll('[name=video]')].map(item => item.value);
      for (const id of ['bank', 'videosField', 'counts']) {
        byId(id).replaceChildren(...fragment.getElementById(id).childNodes);
      }
      byId('bank').value = selectedBank;
      for (const item of settings.querySelectorAll('[name=video]')) item.checked = selectedVideos.has(item.value);
      const container = byId('videosField').querySelector('.videos');
      for (const id of [...chapterOrder].reverse()) {
        const item = [...container.querySelectorAll('[name=video]')].find(field => field.value === id);
        if (item) container.prepend(item.closest('.chapter-row'));
      }
      updateMode();
}

async function postForm(form, data, button) {
  if (form.ariaBusy === 'true') return;
  form.ariaBusy = 'true';
  const inputs = form.querySelectorAll('button, input, select');
  const oldLabel = button.innerHTML;
  for (const field of inputs) field.disabled = true;
  button.textContent = form.id === 'upload' ? '正在上传…' : '正在发送…';
  try {
    const response = await fetch(form.getAttribute('action'), {method: 'POST', body: data});
    const fragment = new DOMParser().parseFromString(await response.text(), 'text/html');
    const message = fragment.getElementById('notice')?.textContent;
    if (!response.ok || !message) {
      const error = response.status === 413 ? '文件过大，请重新选择。' : '请求失败，请刷新页面后重试。';
      notify(message || error, true);
      return;
    }
    if (form.id === 'upload') {
      applyUploaded(fragment);
    }
    if (form.id === 'settings') dirty = false;
    notify(message);
    refresh(false);
  } catch {
    notify('网络连接中断，请检查后台连接后重试。', true);
  } finally {
    button.innerHTML = oldLabel;
    for (const field of inputs) field.disabled = false;
    form.ariaBusy = 'false';
    if (form.id === 'upload') form.reset();
  }
}

settings.onsubmit = event => {
  event.preventDefault();
  const data = new FormData(settings);
  if(data.get('mode')==='Alternating' && data.getAll('tasks').length<2){notify('交替练习至少勾选两项。',true);return;}
  if ((data.get('mode') === 'Video' || data.get('mode')==='Alternating' && data.getAll('tasks').includes('Video')) && !data.has('video')) {
    notify('请上传并勾选至少一段视频。', true);
    return;
  }
  postForm(settings, data, event.submitter || settings.querySelector('[type=submit]'));
};
byId('command').onsubmit = event => {
  event.preventDefault();
  const form = event.target;
  const button = event.submitter;
  const data = new FormData(form);
  data.set('action', button.value);
  const message = button.value === 'start'
    ? '学习端收到指令后会立即进入全屏学习。确认开始吗？'
    : '确认解除当前任务并重新开始本轮游戏计时吗？';
  confirmAction(message, () => postForm(form, data, button));
};

const upload = byId('upload');
const drop = byId('drop');
let failedUploads = [];
function supportedFile(file) {
  const maximum = {csv: 2, mp4: 512}[file.name.split('.').pop().toLowerCase()];
  return maximum && file.size > 0 && file.size <= maximum * 1024 * 1024;
}
async function sendFiles(selection) {
  if (upload.ariaBusy === 'true') return;
  const files = [...selection].filter(file => /\.(csv|mp4)$/i.test(file.name))
    .sort((a,b) => (a.webkitRelativePath || a.name) < (b.webkitRelativePath || b.name) ? -1 : 1);
  if (!files.length) return notify('没有找到 CSV 题库或 MP4 视频。', true);
  if (files.length > 200) return notify('每次最多上传 200 个文件。', true);
  upload.ariaBusy = 'true';
  failedUploads = [];
  byId('retryUpload').hidden = true;
  const controls = [upload.elements.file, byId('folderInput'), byId('chooseFolder'), byId('retryUpload')];
  for (const field of controls) field.disabled = true;
  let successes = 0;
  let fragment;
  try {
    for (const [index, file] of files.entries()) {
      byId('uploadLabel').textContent = '正在上传 ' + (index + 1) + ' / ' + files.length;
      if (!supportedFile(file)) { failedUploads.push(file); continue; }
      try {
        const data = new FormData();
        data.set('csrf', csrf);
        data.set('file', file, file.webkitRelativePath || file.name);
        const response = await fetch('/upload', {method: 'POST', body: data});
        if (!response.ok) throw new Error();
        fragment = new DOMParser().parseFromString(await response.text(), 'text/html');
        successes += 1;
      } catch { failedUploads.push(file); }
    }
    if (fragment) applyUploaded(fragment);
    notify('上传完成：成功 ' + successes + ' 个，失败 ' + failedUploads.length + ' 个。' +
      (failedUploads.length ? '可重试失败文件；CSV 最大 2 MB，单个 MP4 最大 512 MB。' : '素材会自动同步到已配对的学习端。'), failedUploads.length > 0);
  } finally {
    upload.ariaBusy = 'false';
    for (const field of controls) field.disabled = false;
    byId('retryUpload').hidden = failedUploads.length === 0;
    byId('uploadLabel').textContent = '选择文件或拖放到这里';
    upload.reset();
    byId('folderInput').value = '';
  }
}
upload.elements.file.onchange = event => sendFiles(event.target.files);
byId('chooseFolder').onclick = () => byId('folderInput').click();
byId('folderInput').onchange = event => sendFiles(event.target.files);
byId('retryUpload').onclick = () => sendFiles([...failedUploads]);
drop.ondragover = event => { event.preventDefault(); drop.classList.add('hover'); };
drop.ondragleave = () => drop.classList.remove('hover');
drop.ondrop = event => { event.preventDefault(); drop.classList.remove('hover'); sendFiles(event.dataTransfer.files); };
