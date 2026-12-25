// The top row of a test picture holds 16 cells: the wall clock in ms modulo 65536, lowest bit first.
const BITS = 16, WRAP = 2 ** BITS, ROW = 1 / 12;
const $ = id => document.getElementById(id);
let publisher, player;

const status = text => { $('status').textContent = text; };
const run = task => task().catch(e => { status(`error: ${e.message}`); throw e; });

function clockStream() {
  const canvas = Object.assign(document.createElement('canvas'), { width: 1280, height: 720 });
  const g = canvas.getContext('2d');
  const timer = setInterval(() => {
    const now = Date.now(), w = canvas.width / BITS, h = canvas.height * ROW;
    g.fillStyle = '#246'; g.fillRect(0, 0, canvas.width, canvas.height);
    for (let i = 0; i < BITS; i++) {
      g.fillStyle = Math.floor(now / 2 ** i) % 2 ? '#fff' : '#000';
      g.fillRect(i * w, 0, w, h);
    }
    g.fillStyle = '#fff'; g.font = '80px monospace';
    g.fillText(new Date(now).toISOString().slice(11, 23), 320, 400);
  }, 33);
  const audio = new AudioContext(), tone = audio.createOscillator(), out = audio.createMediaStreamDestination();
  tone.connect(out); tone.start();
  const stream = new MediaStream([...canvas.captureStream(30).getTracks(), ...out.stream.getTracks()]);
  stream.cleanup = () => { clearInterval(timer); audio.close(); };
  return stream;
}

// `part` selects the top left share of the picture, such as 0.5 for the first tile of a 2 x 2 composite.
function readClock(video, part) {
  const canvas = Object.assign(document.createElement('canvas'), { width: BITS * 8, height: 96 });
  const g = canvas.getContext('2d');
  g.drawImage(video, 0, 0, video.videoWidth * part, video.videoHeight * part, 0, 0, canvas.width, canvas.height);
  let value = 0;
  for (let i = 0; i < BITS; i++) if (g.getImageData(i * 8 + 4, 4, 1, 1).data[0] > 127) value += 2 ** i;
  return value;
}

const readDelay = (video, part = 1) => (Date.now() - readClock(video, part) % WRAP + WRAP) % WRAP;

async function negotiate(pc, kind, url) {
  await pc.setLocalDescription(await pc.createOffer());
  const query = url ? '' : new URLSearchParams({ app: 'live', stream: $(kind === 'whip' ? 'name' : 'stream').value });
  const res = await fetch(url ?? `/rtc/v1/${kind}/?${query}`,
    { method: 'POST', headers: { 'Content-Type': 'application/sdp' }, body: pc.localDescription.sdp });
  if (!res.ok) throw new Error(`${kind} failed: ${res.status} ${await res.text()}`);
  await pc.setRemoteDescription({ type: 'answer', sdp: await res.text() });
  pc.onconnectionstatechange = () => status(`${kind}: ${pc.connectionState}`);
}

const publish = (source, url) => run(async () => {
  stopPublish();
  const stream = source === 'clock' ? clockStream()
    : source === 'screen' ? await navigator.mediaDevices.getDisplayMedia({ video: true, audio: true })
    : await navigator.mediaDevices.getUserMedia({ video: { width: 1280, height: 720 }, audio: true });
  const pc = new RTCPeerConnection();
  publisher = { pc, stream };
  for (const track of stream.getTracks()) {
    const { sender } = pc.addTransceiver(track, { direction: 'sendonly' });
    if (track.kind !== 'video') continue;
    const params = sender.getParameters();
    params.encodings[0].maxBitrate = 4_000_000;
    params.degradationPreference = 'maintain-resolution';
    await sender.setParameters(params);
  }
  await negotiate(pc, 'whip', url);
  if (!url) $('stream').value = $('name').value;
});

function stopPublish() {
  publisher?.pc.close();
  publisher?.stream.getTracks().forEach(t => t.stop());
  publisher?.stream.cleanup?.();
  publisher = null;
}

const play = (kind, url) => run(async () => {
  stopPlay();
  const video = $('video'), file = ext => url ?? `/live/${encodeURIComponent($('stream').value)}.${ext}`;
  if (kind === 'whep') {
    const pc = new RTCPeerConnection(), media = new MediaStream();
    player = { pc, destroy: () => pc.close() };
    pc.ontrack = e => { media.addTrack(e.track); video.srcObject = media; };
    pc.addTransceiver('video', { direction: 'recvonly' });
    pc.addTransceiver('audio', { direction: 'recvonly' });
    await negotiate(pc, 'whep', url);
  } else if (kind === 'flv') {
    player = mpegts.createPlayer({ type: 'flv', isLive: true, url: new URL(file('flv'), location).href },
      { enableStashBuffer: false, liveBufferLatencyChasing: true });
    player.on(mpegts.Events.ERROR, (type, detail) => status(`flv error: ${type} ${detail}`));
    player.attachMediaElement(video);
    player.load();
  } else if (Hls.isSupported()) {
    player = new Hls();
    const current = player;
    player.on(Hls.Events.ERROR, (_, e) => {
      if (!e.fatal) return;
      status(`hls error: ${e.details}`);
      // The playlist does not exist until the first segment is complete
      if (e.details === Hls.ErrorDetails.MANIFEST_LOAD_ERROR) setTimeout(() => { if (player === current) current.loadSource(file('m3u8')); }, 2000);
    });
    player.on(Hls.Events.MANIFEST_PARSED, () => status('playing hls'));
    player.loadSource(file('m3u8'));
    player.attachMedia(video);
  } else {
    const retry = () => setTimeout(() => { video.src = file('m3u8'); video.play().catch(() => {}); }, 2000);
    video.addEventListener('error', retry);
    player = { destroy: () => video.removeEventListener('error', retry) };
    video.src = file('m3u8');
  }
  status(`playing ${kind}`);
  video.play().catch(() => {});
});

function stopPlay() {
  player?.destroy();
  player = null;
  const video = $('video');
  video.srcObject = null;
  video.removeAttribute('src');
  video.load();
}
