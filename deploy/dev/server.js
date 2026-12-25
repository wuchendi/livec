// Gives the front a local port, which nsl needs, and passes every byte through.
import net from 'node:net';

const { PORT, FRONT = 'livec-front-1' } = process.env;
net.createServer(client => {
  const front = net.connect(8080, FRONT);
  for (const [from, to] of [[client, front], [front, client]]) {
    from.pipe(to);
    from.on('error', () => to.destroy());
    from.on('close', () => to.destroy());
  }
}).listen(PORT);
