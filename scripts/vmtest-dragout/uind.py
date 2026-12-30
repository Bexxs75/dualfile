#!/usr/bin/env python3
# uinput absolute pointer daemon; commands via unix socket /tmp/uind.sock: "m X Y" "d" "u" "K 1|0" (Shift) "s SEC" "drag x1 y1 x2 y2 hold"
import os, fcntl, struct, socket, time, sys
W,H=1920,1080
UI_SET_EVBIT=0x40045564; UI_SET_KEYBIT=0x40045565; UI_SET_ABSBIT=0x40045567; UI_DEV_CREATE=0x5501
EV_SYN,EV_KEY,EV_ABS=0,1,3; BTN_LEFT=0x110; ABS_X,ABS_Y=0,1
fd=os.open('/dev/uinput',os.O_WRONLY|os.O_NONBLOCK)
for ev in (EV_KEY,EV_ABS): fcntl.ioctl(fd,UI_SET_EVBIT,ev)
fcntl.ioctl(fd,UI_SET_KEYBIT,BTN_LEFT)
for a in (ABS_X,ABS_Y): fcntl.ioctl(fd,UI_SET_ABSBIT,a)
name=b'uind-tablet'.ljust(80,b'\0')
absmax=[0]*64; absmin=[0]*64; absfuzz=[0]*64; absflat=[0]*64
absmax[ABS_X]=W-1; absmax[ABS_Y]=H-1
os.write(fd, name+struct.pack('<HHHH',3,0x1234,0x5678,1)+struct.pack('<I',0)+struct.pack('<64i',*absmax)+struct.pack('<64i',*absmin)+struct.pack('<64i',*absfuzz)+struct.pack('<64i',*absflat))
fcntl.ioctl(fd,UI_DEV_CREATE)
def emit(t,c,v,dev=fd):
    os.write(dev,struct.pack('llHHi',0,0,t,c,v))
def syn(dev=fd): emit(EV_SYN,0,0,dev)
# Eigene Tastatur nur fuer Shift: so laesst sich die Taste waehrend eines Zugs halten (VNC tippt nur).
KEY_LEFTSHIFT=42
kbd=os.open('/dev/uinput',os.O_WRONLY|os.O_NONBLOCK)
fcntl.ioctl(kbd,UI_SET_EVBIT,EV_KEY); fcntl.ioctl(kbd,UI_SET_KEYBIT,KEY_LEFTSHIFT)
os.write(kbd, b'uind-keyboard'.ljust(80,b'\0')+struct.pack('<HHHH',3,0x1234,0x5679,1)+struct.pack('<I',0)+bytes(4*64*4))
fcntl.ioctl(kbd,UI_DEV_CREATE)
def shift(v): emit(EV_KEY,KEY_LEFTSHIFT,v,kbd); syn(kbd)
cur=[W//2,H//2]
def move(x,y):
    cur[0],cur[1]=x,y; emit(EV_ABS,ABS_X,int(x)); emit(EV_ABS,ABS_Y,int(y)); syn()
def btn(v): emit(EV_KEY,BTN_LEFT,v); syn()
def glide(x2,y2,steps=40,dt=0.02):
    x1,y1=cur
    for k in range(1,steps+1):
        move(x1+(x2-x1)*k/steps,y1+(y2-y1)*k/steps); time.sleep(dt)
def run(line):
    p=line.split(); c=p[0]
    if c=='m': move(float(p[1]),float(p[2]))
    elif c=='g': glide(float(p[1]),float(p[2]))
    elif c=='d': btn(1)
    elif c=='u': btn(0)
    elif c=='K': shift(int(p[1]))
    elif c=='s': time.sleep(float(p[1]))
    elif c=='click': move(float(p[1]),float(p[2])); time.sleep(0.15); btn(1); time.sleep(0.08); btn(0)
    elif c=='dbl': move(float(p[1]),float(p[2])); time.sleep(0.15); [ (btn(1),time.sleep(0.06),btn(0),time.sleep(0.09)) for _ in (0,1)]
    elif c=='rclick': pass
    elif c=='drag':  # x1 y1 x2 y2 [hold_at_end]
        x1,y1,x2,y2=map(float,p[1:5]); hold=float(p[5]) if len(p)>5 else 1.0
        glide(x1,y1,15); time.sleep(0.3); btn(1); time.sleep(0.25)
        glide(x1+12,y1+4,6,0.03); glide(x2,y2,60,0.025); time.sleep(hold); btn(0); time.sleep(0.3)
    return 'ok\n'
time.sleep(1)
sp='/tmp/uind.sock'
try: os.unlink(sp)
except FileNotFoundError: pass
s=socket.socket(socket.AF_UNIX); s.bind(sp); s.listen(4)
while True:
    c,_=s.accept(); data=c.makefile().read()
    out=''
    for l in data.strip().splitlines():
        try: out+=run(l)
        except Exception as e: out+=f'err {e}\n'
    c.sendall(out.encode()); c.close()
