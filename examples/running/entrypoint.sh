#!/bin/sh
# The first process of a container. SIGTERM does nothing to a first process that does not ask for it, and doom
# does not, so this turns it into an orderly stop.
umask 077
trap 'asked=yes; doom stop data/control' TERM INT
doom run shop.deployed --audit &
server=$!
# A signal ends the wait too. Only one that no signal ended knows how the server did.
asked=yes
while [ "$asked" ]; do
    asked=
    wait "$server"
    code=$?
done
exit "$code"
