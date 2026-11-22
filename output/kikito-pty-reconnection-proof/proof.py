import json, os, re, socket, subprocess, sys, threading, time
from pathlib import Path
from winpty import PtyProcess

def rpc(sock, payload):
    sock.sendall((json.dumps(payload)+'\n').encode())
    response=b''
    while not response.endswith(b'\n'):
        part=sock.recv(65536)
        if not part: raise RuntimeError('broker disconnected')
        response += part
    return json.loads(response)

def broker(portfile):
    pty=PtyProcess.spawn('cmd.exe /Q', dimensions=(25, 80))
    content=[]
    def read():
        while pty.isalive():
            try: content.append(pty.read(4096))
            except EOFError: break
    threading.Thread(target=read, daemon=True).start()
    server=socket.socket(); server.bind(('127.0.0.1',0)); server.listen()
    Path(portfile).write_text(str(server.getsockname()[1]))
    try:
        while True:
            conn,_=server.accept()
            with conn, conn.makefile('rb') as f:
              try:
                for line in f:
                    msg=json.loads(line)
                    if msg['op']=='write': pty.write(msg['value'])
                    if msg['op']=='stop':
                        conn.sendall(b'{"ok":true}\n'); return
                    result={'pid':pty.pid,'alive':pty.isalive(),'output':''.join(content)[-32000:]}
                    conn.sendall((json.dumps(result)+'\n').encode())
              except (ConnectionResetError, BrokenPipeError):
                pass
    finally:
        pty.terminate(force=True); server.close()

def frontend(port):
    sock=socket.create_connection(('127.0.0.1',int(port)))
    result=rpc(sock,{'op':'write','value':'echo KIKITO_FIRST_%RANDOM%\r'})
    print(result['pid'],flush=True)
    os._exit(17)

def controller():
    tmp=Path(os.environ['TEMP'])/'kikito-pty-proof-port.txt'
    tmp.unlink(missing_ok=True)
    flags=subprocess.CREATE_NO_WINDOW
    p=subprocess.Popen([sys.executable,__file__,'broker',str(tmp)],creationflags=flags)
    try:
        deadline=time.monotonic()+15
        while not tmp.exists() and time.monotonic()<deadline:
            if p.poll() is not None: raise RuntimeError('broker failed')
            time.sleep(.05)
        port=int(tmp.read_text())
        a=subprocess.run([sys.executable,__file__,'frontend',str(port)],capture_output=True,text=True,timeout=10,creationflags=flags)
        assert a.returncode==17, (a.returncode,a.stderr)
        firstpid=int(a.stdout.strip())
        with socket.create_connection(('127.0.0.1',port)) as sock:
            second=rpc(sock,{'op':'write','value':'echo KIKITO_SECOND_%RANDOM%\r'})
            deadline=time.monotonic()+10
            while time.monotonic()<deadline:
                result=rpc(sock,{'op':'snapshot'})
                if re.search(r'KIKITO_FIRST_\d+', result['output']) and re.search(r'KIKITO_SECOND_\d+', result['output']): break
                time.sleep(.05)
            assert result['alive'] and result['pid']==firstpid
            assert re.search(r'KIKITO_FIRST_\d+', result['output']) and re.search(r'KIKITO_SECOND_\d+', result['output'])
            print('OK: disconnected frontend; reconnected to same live shell; output from both clients received')
            rpc(sock,{'op':'stop'})
        p.wait(timeout=10)
    finally:
        if p.poll() is None: p.terminate(); p.wait(timeout=10)
        tmp.unlink(missing_ok=True)

if __name__=='__main__':
    if len(sys.argv)==1: controller()
    elif sys.argv[1]=='broker': broker(sys.argv[2])
    else: frontend(sys.argv[2])
