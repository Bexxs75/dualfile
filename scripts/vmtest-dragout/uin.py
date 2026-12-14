#!/usr/bin/env python3
import socket,sys
s=socket.socket(socket.AF_UNIX); s.connect('/tmp/uind.sock'); s.sendall(sys.stdin.read().encode() if len(sys.argv)<2 else '\n'.join(sys.argv[1:]).encode()); s.shutdown(1); print(s.makefile().read(),end='')
