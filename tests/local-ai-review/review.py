"""A bigger model reads over drafts run.py saved, asked with the app's own words
(ASK in localai_review.rs), and what it finds is put in by the same rules.
review.py <from arm> <new arm> <effort low|high> <at once> [task,task]"""
import os,sys,re,json
sys.path.insert(0,os.path.dirname(os.path.abspath(__file__))); from run import *
src=open(os.path.dirname(os.path.abspath(__file__))+"/../../crates/discovery-core/src/localai_review.rs").read()
ASK=json.loads('"'+re.search(r'const ASK: &str = "(.*?)(?<!\\)";',src,re.S).group(1).replace("\\\n","")+'"')
def words(q,d): return f"A quicker model wrote a draft for the person below. Find what is really wrong in it, before they rely on it.\n\n<request>\n{q}\n</request>\n\n<draft>\n{d}\n</draft>\n\n{ASK}"
S={"type":"string"}; SHAPE={"type":"object","required":["problems"],"properties":{"problems":{"type":"array","maxItems":8,"items":{"type":"object","required":["quote","until","why","put"],"properties":{"quote":S,"until":S,"why":S,"put":S}}}}}
def place(t,q):
    q=q.strip()
    if not q: return None
    n=t.count(q)
    if n: return (t.index(q),t.index(q)+len(q)) if n==1 else None
    w=re.sub(r"\s","",q); h=[(i,c) for i,c in enumerate(t) if not c.isspace()]; s="".join(c for _,c in h)
    if len(w)<8 or s.count(w)!=1: return None
    i=s.index(w); return h[i][0],h[i+len(w)-1][0]+1
def mend(t,found):
    sp=[];left=[]
    for f in found:
        p=place(t,f["quote"]); u=f.get("until","").strip()
        if p and u:
            e=place(t,u); p=(p[0],e[1]) if e and e[1]>=p[1] else None
        if not p: left.append(f)
        elif all(p[1]<=a or p[0]>=b for a,b,_ in sp): sp.append((*p,f))
    for a,b,f in sorted(sp,key=lambda x:-x[0]): t=t[:a]+f["put"].strip()+t[b:]
    return t,left
if __name__=="__main__":
    frm,arm,eff,n=sys.argv[1],sys.argv[2],sys.argv[3],int(sys.argv[4]); H=have(); done={r["task"] for r in H if r["arm"]==arm}
    only=sys.argv[5].split(",") if len(sys.argv)>5 else list(T)
    D=[r for k in only for r in H if r["arm"]==frm and r["task"]==k and r["why"]=="stop" and k not in done]
    def one(k):
        d=next(r for r in D if r["task"]==k); q,g=T[k]
        r=ask([{"role":"user","content":words(q,d["text"])}],True,6000,0.2,{"chat_template_kwargs":{"reasoning_effort":eff},"response_format":{"type":"json_schema","json_schema":{"name":"l","schema":SHAPE}}})
        r.update(arm=arm,task=k,before=d["faults"])
        try: F=[f for f in json.loads(r["text"])["problems"] if f["quote"]!=f["put"]]
        except Exception as e: F=[]; r["bad"]=str(e)
        new,left=mend(d["text"],F); r.update(found=F,left=left,new=new); r["faults"]=g(new); r["was"]=d["faults"]; save(r)
        print("   ",k,"before",d["faults"],"| found",len(F),"left",len(left),"| after",r["faults"],flush=True); return r
    pool([r["task"] for r in D],one,n)
