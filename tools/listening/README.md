# listening

Tells whether something in its container listens on each of the given ports: `listening 8080 8081`
exits 0 when each is listened on, and 1 when one is not or none is given. It is no unit, and only
the health checks of the Compose files run it, inside each container: the images stand on a base
with no shell, so nothing else in them can ask. The root `Dockerfile` builds it in a cargo build of
its own and puts it in the image of every program but the key maker, which serves nothing, and
`sandbox`, which listens on no port.

It reads the tables of sockets Linux keeps in `/proc/net`, so it opens no connection, works on Linux
alone and prints nothing. Whoever ran it inside a container would learn only which of that
container's ports are open.
