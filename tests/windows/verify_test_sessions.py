"""Verify local stdio session permissions and tab ownership using an isolated profile."""
import ctypes,json,os,sqlite3,subprocess,sys,tempfile,threading
from pathlib import Path
from verify_engine_suggestions import wait
from verify_link_preview import windows
def run(exe):
    user=ctypes.windll.user32
    results={}
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
        data=Path(tmp)/'AerisPrototype';data.mkdir()
        with sqlite3.connect(data/'library.sqlite') as db:
            db.execute('CREATE TABLE desktop_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL)')
            db.executemany('INSERT INTO desktop_settings VALUES(?,1)',[(s,) for s in ('developer_script_session','developer_agent_session')])
        for mode in ('bench','mcp'):
            proc=subprocess.Popen([str(exe),'--'+mode],stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True,encoding='utf8',env=dict(os.environ,LOCALAPPDATA=tmp))
            try:
                dialog=wait(lambda:next(iter(windows(proc.pid,'#32770')),None),'per-connection consent')
                user.PostMessageW(dialog,0x111,6,0)
                def send(method,params):
                    msg={'id':1,'method':method,'params':params}
                    if mode=='mcp':msg['jsonrpc']='2.0'
                    proc.stdin.write(json.dumps(msg)+'\n');proc.stdin.flush()
                    data=[]
                    worker=threading.Thread(target=lambda:data.append(proc.stdout.readline()),daemon=True);worker.start();worker.join(25)
                    assert data and data[0],method
                    return json.loads(data[0])
                def tool(name,arguments):
                    if mode=='bench': return send(name,arguments)
                    ans=send('tools/call',{'name':name,'arguments':arguments})['result']
                    return {'error':True} if ans.get('isError') else {'result':json.loads(ans['content'][0]['text'])}
                if mode=='mcp':
                    assert send('initialize',{})['result']['capabilities']['tools']=={}
                    assert len(send('tools/list',{})['result']['tools'])==4
                assert tool('list_tabs',{})['result']==[]
                assert 'error' in tool('open_tab',{'url':'https://unapproved.example/'})
                assert 'error' in tool('close_tab',{'id':1})
                tab=tool('open_tab',{'url':'aeris://scroll'})['result']['id']
                assert any(t['id']==tab for t in tool('list_tabs',{})['result'])
                assert 'result' in tool('select_tab',{'id':tab})
                assert 'result' in tool('close_tab',{'id':tab})
                assert tool('list_tabs',{})['result']==[]
                proc.stdin.close();proc.wait(15);assert proc.returncode==0
                results[mode+'_isolated_tabs_and_scope']=True
            finally:
                if proc.poll() is None:proc.terminate();proc.wait()
    return results
if __name__=='__main__':print(json.dumps(run(Path(sys.argv[1]).resolve())))
