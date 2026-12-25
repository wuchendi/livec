// Creates an RTMP ingress for the room and prints its publish address.
import { IngressClient, IngressInput } from 'livekit-server-sdk';

const client = new IngressClient('http://livekit:7880', process.env.LIVEKIT_API_KEY, process.env.LIVEKIT_API_SECRET);
const info = await client.createIngress(IngressInput.RTMP_INPUT,
  { name: 'obs', roomName: 'stage', participantIdentity: 'obs', participantName: 'obs' });
console.log(`${info.url}/${info.streamKey}`);
