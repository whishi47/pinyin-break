'use strict';

const byId = id => document.getElementById(id);

function showNotice(message, isError = false) {
  const el = byId('liveNotice');
  if (!el) return;
  el.textContent = message;
  el.hidden = !message;
  el.className = 'alert ' + (isError ? 'alert-error' : 'alert-success');
  if (message) el.scrollIntoView({ behavior: 'smooth', block: 'nearest' });
}

function fmtDuration(sec) {
  if (sec == null) return '—';
  return Math.floor(sec / 60) + ' 分 ' + (sec % 60) + ' 秒';
}

// ---------- Dashboard Live Status & Pair Code ----------
const devicePanel = byId('devicePanel');
if (devicePanel) {
  const csrf = devicePanel.dataset.csrf;
  const deviceId = devicePanel.dataset.deviceId;
  let pairTimer = null;
  let prevDeviceCount = null;
  let dirty = false;

  const settingsForm = byId('settingsForm');
  function updateModeVisibility() {
    if (!settingsForm) return;
    const mode = settingsForm.elements.mode?.value || 'Typing';
    const subjectEl = byId('subjectSelect');
    if (subjectEl && subjectEl.value === 'WorkBuddy' && byId('bankSelect')) {
      byId('bankSelect').value = '';
    }
    const bankField = byId('bankField');
    const practiceField = byId('practiceField');
    const tasksField = byId('tasksField');
    const videosField = byId('videosField');
    if (bankField) bankField.hidden = mode === 'Video';
    if (practiceField) practiceField.hidden = mode === 'Video';
    if (tasksField) tasksField.hidden = mode !== 'Alternating';
    const videoChecked = !!settingsForm.querySelector('[name="tasks"][value="Video"]:checked');
    if (videosField) videosField.hidden = !(mode === 'Video' || (mode === 'Alternating' && videoChecked));
  }

  if (settingsForm) {
    settingsForm.addEventListener('input', () => {
      dirty = true;
      const badge = byId('syncBadge');
      if (badge) badge.textContent = '待发布';
      updateModeVisibility();
    });
    settingsForm.addEventListener('click', event => {
      const moveBtn = event.target.closest('[data-move]');
      if (moveBtn) {
        const row = moveBtn.closest('.chapter-item');
        const dir = Number(moveBtn.dataset.move);
        const neighbor = dir < 0 ? row.previousElementSibling : row.nextElementSibling;
        if (neighbor) {
          if (dir < 0) neighbor.before(row);
          else neighbor.after(row);
          dirty = true;
          const badge = byId('syncBadge');
          if (badge) badge.textContent = '待发布';
        }
      }
      const stepBtn = event.target.closest('[data-step]');
      if (stepBtn) {
        const input = stepBtn.parentElement.querySelector('input');
        const next = Number(input.value) + Number(stepBtn.dataset.step);
        input.value = Math.max(Number(input.min), Math.min(Number(input.max), next));
        dirty = true;
      }
    });
    updateModeVisibility();
  }

  async function pollStatus(manual = false) {
    if (document.hidden && !manual) return;
    const url = deviceId ? `/api/status?device=${encodeURIComponent(deviceId)}` : '/api/status';
    try {
      const res = await fetch(url, { headers: { Accept: 'application/json' } });
      if (!res.ok) return;
      const data = await res.json();
      if (!data.ok) return;
      if (prevDeviceCount !== null && data.device_count !== prevDeviceCount) {
        location.reload();
        return;
      }
      prevDeviceCount = data.device_count;
      const st = data.status || {};
      const tasks = { Typing: '答题练习', Video: '看视频', Choice: 'AI 阅读答题', None: '暂无任务' };
      const timing = { playing: '正在计时', idle: '等待游戏进入前台', disabled: '计时已关闭' };

      if (byId('todayVal')) byId('todayVal').textContent = fmtDuration(st.Today);
      if (byId('roundVal')) byId('roundVal').textContent = fmtDuration(st.Round);
      if (byId('lessonVal')) byId('lessonVal').textContent = data.online ? (tasks[st.Lesson] || '暂无任务') : '—';
      if (byId('targetVal')) byId('targetVal').textContent = st.Game || (data.latest ? '未识别程序' : '等待连接');
      if (byId('timingVal')) byId('timingVal').textContent = data.online ? (timing[st.Timing] || '') : '';
      if (byId('receiptText')) byId('receiptText').textContent = data.receipt || '';
      if (byId('onlineBadge')) {
        byId('onlineBadge').textContent = data.online ? '在线' : (data.latest ? '离线' : '未连接');
        byId('onlineBadge').classList.toggle('live', !!data.online);
      }
      if (byId('lastSeenText')) {
        byId('lastSeenText').textContent = data.latest ? '上次同步 ' + data.latest : '安装学习端后输入 8 位配对码即可连上';
      }
      if (!dirty && byId('syncBadge')) byId('syncBadge').textContent = data.sync;
      if (byId('quotaSummary') && data.used_text && data.quota_text) {
        byId('quotaSummary').textContent = `${data.used_text} / ${data.quota_text}`;
      }
      if (manual) showNotice('已刷新最新设备状态。', false);
    } catch {
      if (manual) showNotice('刷新状态失败，请检查网络连接。', true);
    }
  }

  const refreshBtn = byId('refreshBtn');
  if (refreshBtn) refreshBtn.onclick = () => pollStatus(true);
  setInterval(() => pollStatus(false), 5000);
  pollStatus(false);

  // Pair code UI
  const pairBox = byId('pairBox');
  if (byId('openPairBtn') && pairBox) {
    byId('openPairBtn').onclick = () => { pairBox.hidden = !pairBox.hidden; };
  }
  if (byId('closePairBtn') && pairBox) {
    byId('closePairBtn').onclick = () => { pairBox.hidden = true; };
  }

  async function requestPairCode(rebind) {
    clearInterval(pairTimer);
    const out = byId('pairCodeOut');
    const exp = byId('pairExpiresText');
    out.textContent = '生成中…';
    const body = new URLSearchParams({ csrf, device_name: byId('pairDeviceName')?.value || '孩子的电脑' });
    if (rebind && deviceId) body.set('device_id', deviceId);
    try {
      const res = await fetch('/devices/pair-code', {
        method: 'POST',
        headers: { 'X-Requested-With': 'fetch', Accept: 'application/json' },
        body,
      });
      const data = await res.json();
      if (!res.ok || !data.ok) {
        out.textContent = '•••• ••••';
        exp.textContent = data.error || '生成配对码失败。';
        showNotice(data.error || '生成配对码失败。', true);
        return;
      }
      out.textContent = data.code.slice(0, 4) + ' ' + data.code.slice(4);
      const deadline = Date.now() + data.seconds * 1000;
      const tick = () => {
        const left = Math.ceil((deadline - Date.now()) / 1000);
        if (left <= 0) {
          clearInterval(pairTimer);
          out.textContent = '•••• ••••';
          exp.textContent = '配对码已过期，请重新生成。';
          return;
        }
        exp.textContent = `有效期 ${Math.floor(left / 60)}:${String(left % 60).padStart(2, '0')}，仅可使用一次。`;
      };
      tick();
      pairTimer = setInterval(tick, 1000);
    } catch {
      out.textContent = '•••• ••••';
      exp.textContent = '网络异常，请重试。';
    }
  }

  if (byId('newPairBtn')) byId('newPairBtn').onclick = () => requestPairCode(false);
  if (byId('rebindPairBtn')) byId('rebindPairBtn').onclick = () => requestPairCode(true);

  // Remote command confirmation
  const cmdForm = document.querySelector('[data-ajax-cmd]');
  if (cmdForm) {
    cmdForm.addEventListener('submit', async event => {
      event.preventDefault();
      const action = event.submitter?.value;
      const text = action === 'start'
        ? '学习端收到后会立即进入全屏学习，确定发送吗？'
        : '确定解除当前学习并恢复游戏计时吗？';
      if (!confirm(text)) return;
      const fd = new FormData(cmdForm);
      fd.set('action', action);
      try {
        const res = await fetch(cmdForm.action, {
          method: 'POST',
          headers: { 'X-Requested-With': 'fetch', Accept: 'application/json' },
          body: fd,
        });
        const data = await res.json();
        showNotice(data.ok ? data.message : (data.error || '发送失败'), !data.ok);
        pollStatus(false);
      } catch {
        showNotice('网络异常，指令发送失败。', true);
      }
    });
  }
}

// ---------- Multi-file Upload with Quota Feedback ----------
const uploadZone = byId('uploadZone');
if (uploadZone) {
  const csrf = uploadZone.dataset.csrf;
  const maxVideo = Number(uploadZone.dataset.maxVideo || 0);
  const filePicker = byId('filePicker');
  const folderPicker = byId('folderPicker');
  const statusEl = byId('uploadStatus');

  if (byId('pickFilesBtn')) byId('pickFilesBtn').onclick = () => filePicker.click();
  if (byId('pickFolderBtn')) byId('pickFolderBtn').onclick = () => folderPicker.click();

  async function uploadFiles(fileList) {
    const files = [...fileList]
      .filter(f => /\.(csv|mp4)$/i.test(f.name))
      .sort((a, b) => ((a.webkitRelativePath || a.name) < (b.webkitRelativePath || b.name) ? -1 : 1));
    if (!files.length) {
      showNotice('未找到有效的 CSV 题库或 MP4 视频文件。', true);
      return;
    }
    let okCount = 0;
    let lastError = '';
    for (let i = 0; i < files.length; i++) {
      const f = files[i];
      const name = f.webkitRelativePath || f.name;
      statusEl.textContent = `正在上传 (${i + 1}/${files.length})：${name}`;
      if (/\.mp4$/i.test(f.name) && maxVideo > 0 && f.size > maxVideo) {
        lastError = `「${name}」超过当前套餐单文件上限。`;
        continue;
      }
      const fd = new FormData();
      fd.set('csrf', csrf);
      fd.set('file', f, name);
      try {
        const res = await fetch('/assets/upload', {
          method: 'POST',
          headers: { 'X-Requested-With': 'fetch', Accept: 'application/json' },
          body: fd,
        });
        const data = await res.json();
        if (res.ok && data.ok) {
          okCount += 1;
        } else {
          lastError = data.error || `「${name}」上传失败`;
        }
      } catch {
        lastError = `「${name}」网络中断`;
      }
    }
    statusEl.textContent = '选择文件或把 CSV / MP4 拖到这里';
    filePicker.value = '';
    folderPicker.value = '';
    if (okCount > 0) {
      showNotice(`上传完成：成功 ${okCount} 个${lastError ? '，部分失败：' + lastError : '，页面即将刷新。'}`, !!lastError);
      setTimeout(() => location.reload(), 900);
    } else {
      showNotice(lastError || '上传失败，请重试。', true);
    }
  }

  filePicker.onchange = e => uploadFiles(e.target.files);
  folderPicker.onchange = e => uploadFiles(e.target.files);
  uploadZone.addEventListener('dragover', e => { e.preventDefault(); uploadZone.classList.add('hover'); });
  uploadZone.addEventListener('dragleave', () => uploadZone.classList.remove('hover'));
  uploadZone.addEventListener('drop', e => {
    e.preventDefault();
    uploadZone.classList.remove('hover');
    uploadFiles(e.dataTransfer.files);
  });
}

// ---------- Admin Copy Keys Button ----------
const copyKeysBtn = byId('copyKeysBtn');
if (copyKeysBtn && byId('generatedKeysText')) {
  copyKeysBtn.onclick = async () => {
    const ta = byId('generatedKeysText');
    try {
      await navigator.clipboard.writeText(ta.value);
      copyKeysBtn.textContent = '已复制';
    } catch {
      ta.select();
      document.execCommand('copy');
      copyKeysBtn.textContent = '已复制';
    }
  };
}
