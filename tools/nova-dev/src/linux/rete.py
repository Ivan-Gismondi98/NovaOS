#!/usr/bin/python3.12
import socket

try:
    porta = socket.create_server(("127.0.0.1", 0))
except PermissionError:
    print("Rete negata")
else:
    socket.create_connection(porta.getsockname()).sendall(b"ciao")
    print("Rete concessa:", porta.accept()[0].recv(4).decode())
