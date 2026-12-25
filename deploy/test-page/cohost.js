let room;

const join = (source, url = $('url').value, token = $('token').value) => run(async () => {
  const { Room, RoomEvent, Track } = LivekitClient;
  room = new Room({ adaptiveStream: false, dynacast: true });
  room.on(RoomEvent.TrackSubscribed, (track, _, participant) => {
    const element = track.attach();
    element.dataset.identity = participant.identity;
    $('stage').append(element);
  });
  room.on(RoomEvent.TrackUnsubscribed, track => track.detach().forEach(e => e.remove()));
  room.on(RoomEvent.ConnectionStateChanged, state => status(state));
  await room.connect(url, token);
  if (source === 'camera') return room.localParticipant.enableCameraAndMicrophone();
  const stream = clockStream(), [video] = stream.getVideoTracks(), [audio] = stream.getAudioTracks();
  await room.localParticipant.publishTrack(video, { source: Track.Source.Camera, videoCodec: 'h264', simulcast: false });
  await room.localParticipant.publishTrack(audio, { source: Track.Source.Microphone });
});
