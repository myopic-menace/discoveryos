"""Jobs with known answers for a model behind llama-server on port 8099.
run.py <arm> <think 0|1> <at once> [task,task]   answers go to $OUT (out.jsonl)."""
import os,sys,json,time,urllib.request,threading,queue,datetime
sys.path.insert(0,os.path.dirname(os.path.abspath(__file__))); from tasks import T
OUT=os.environ.get("OUT","out.jsonl")
SYS="You are Local AI, a helpful assistant on this person's own computer. Answer in plain words, short and complete. Today is Saturday, January 2, 2027."
def ask(msgs,think,most=6000,temp=0.7,extra=None):
    b={"messages":msgs,"stream":False,"temperature":temp,"top_p":0.95,"top_k":20,"max_tokens":most,"chat_template_kwargs":{"enable_thinking":think}}; b.update(extra or {})
    t=time.time(); r=json.load(urllib.request.urlopen(urllib.request.Request("http://127.0.0.1:8099/v1/chat/completions",json.dumps(b).encode(),{"Content-Type":"application/json"}),timeout=7200))
    m=r["choices"][0]["message"]; return {"text":m.get("content") or "","think":m.get("reasoning_content") or "","why":r["choices"][0]["finish_reason"],"out":r["usage"]["completion_tokens"],"in":r["usage"]["prompt_tokens"],"secs":round(time.time()-t),"tps":r.get("timings",{}).get("predicted_per_second")}
def pool(jobs,f,n):
    q=queue.Queue(); [q.put(j) for j in jobs]; L=threading.Lock()
    def w():
        while True:
            try: j=q.get_nowait()
            except queue.Empty: return
            try: r=f(j)
            except Exception as e: print("ERR",j,e,flush=True); continue
            with L: print(datetime.datetime.now().strftime("%H:%M"),j,r.get("out"),r.get("secs"),r.get("faults"),flush=True)
    t=[threading.Thread(target=w) for _ in range(n)]; [x.start() for x in t]; [x.join() for x in t]
def save(r,file=OUT):
    with open(file,"a") as f: f.write(json.dumps(r)+"\n")
def have(file=OUT):
    try: return [json.loads(l) for l in open(file)]
    except FileNotFoundError: return []
if __name__=="__main__":
    arm,think,n=sys.argv[1],sys.argv[2]=="1",int(sys.argv[3]); only=sys.argv[4].split(",") if len(sys.argv)>4 else list(T)
    done={(r["arm"],r["task"]) for r in have()}
    def one(k):
        q,g=T[k]; r=ask([{"role":"system","content":SYS},{"role":"user","content":q}],think); r.update(arm=arm,task=k)
        r["faults"]=g(r["text"]) if r["why"]=="stop" else ["cut short"]; save(r); return r
    pool([k for k in only if (arm,k) not in done],one,n)
