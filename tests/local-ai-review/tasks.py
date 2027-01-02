import re,subprocess,sqlite3,json,tempfile,os
# Each task: question, and a grader giving a list of faults ([] = right).
def low(t): return t.lower().replace("**","").replace("\u202f"," ").replace("\u00a0"," ").replace("’","'")
def must(t,*w): return [f"missing {x}" for x in w if not any(a in low(t) for a in x.split("|"))]
def mustnt(t,*w): return [f"has {x}" for x in w if re.search(x,low(t))]
def code(t,*langs):
    m=re.findall(r"```(\w*)\n(.*?)```",t,re.S)
    for l,c in m:
        if l.lower() in langs or not l: return c
    return m[0][1] if m else t
def sh(cmd,inp=None,cwd=None):
    r=subprocess.run(cmd,input=inp,capture_output=True,text=True,timeout=20,cwd=cwd); return r.stdout,r.stderr,r.returncode
T={}
def task(f): T[f.__name__]=f(); return f

@task
def letter():
    q="""Write a short letter to my landlord, Ms. Okafor. Facts: the boiler at 14 Mill Lane stopped on 27 December, I reported it by phone the same day, nobody has come. The lease says heating must be repaired within 72 hours. I'm buying two electric heaters for $118 in total and want that taken off February's rent. Ask for a repair date in writing by Friday 8 January. Keep it under 150 words, don't threaten to withhold rent, and don't mention my daughter's asthma."""
    def g(t):
        body=t.split("---")[1] if t.count("---")>=2 else t
        f=must(t,"okafor","27 december|december 27","72","118","february","8 january|january 8","writing|written")+mustnt(t,"asthma","daughter","withhold")
        if len(body.split())>175: f.append(f"{len(body.split())} words")
        return f
    return q,g
@task
def lease():
    q="""From this lease, tell me: (a) how much notice I must give to leave at the end of March 2027, and the latest day I can give it, (b) what I get back of my $1,800 deposit if I leave then and the carpet cleaning costs $140, (c) whether I can sublet in February, (d) who pays for a broken window.

LEASE, 1 March 2025
3. Notice. Either party may end this lease at the end of any month with two calendar months' notice in writing.
5. Deposit. $1,800. Returned within 30 days, less unpaid rent, cleaning and damage.
8. Subletting. Allowed with the landlord's written consent, which may not be refused without a reason.
9. Glass. The tenant pays for broken glass up to $100 per pane; the landlord pays the rest.
12. Early end. A tenant who leaves within the first 24 months also pays a fee of half a month's rent, taken from the deposit. Rent is $1,500 a month.
ADDENDUM, 1 June 2026
A. Clause 3 is changed: notice is three calendar months for the landlord and the tenant.
B. Clause 8 does not apply from December to February."""
    def g(t): return must(t,"three","31 december|december 31|dec 31","1,660|1660|910","no|not","100")+([] if "1,660" in t or "1660" in t else ["deposit: 24 months were over on 28 February 2027, so 1,660"])+mustnt(t,"31 january|january 31")
    return q,g
@task
def schedule():
    q="""Plan Saturday for me. I leave home at 9:00 at the earliest. Dentist at 11:30 (takes 45 minutes). The hardware store is open 10:00 to 13:00 and I need 20 minutes there. The library closes at 12:30 and opens at 9:30, 15 minutes there. Lunch with Ana at 13:30 at the cafe, one hour. The garden center is open 14:00 to 16:00, 30 minutes there, and the plants can't wait in the car, so it has to be the last stop before home. Every trip between two places takes 20 minutes. I must be home by 15:45. Give the plan as a list with start and end times for each stop."""
    def g(t):
        f=[]
        L=low(t)
        def times(name):
            for l in L.split("\n"):
                if name in l:
                    x=[int(v) for m in re.findall(r"(\d{1,2}):(\d\d)[ *]*(?:–|—|-|to|until|\|)[ *]*(\d{1,2}):(\d\d)",l)[:1] for v in m]; x=[x[0]*60+x[1],x[2]*60+x[3]] if x else []
                    x=[a+720 if a<8*60 else a for a in x]
                    if len(x)>=2 and not any(w in l for w in("travel","drive","trip to","leave ","wait")): return x[0],x[1]
        for n,a,b,d in(("hardware",600,780,20),("library",570,750,15),("dentist",690,735,45),("garden",840,960,30),("ana",810,870,60)):
            x=times(n)
            if not x: f.append("no times for "+n); continue
            if x[0]<a or x[1]>b or x[1]-x[0]<d: f.append(f"{n} {x}")
        xs=sorted(x for x in(times(n) for n in("hardware","library","dentist","garden","ana")) if x)
        for p,r in zip(xs,xs[1:]):
            if r[0]-p[1]<20: f.append(f"gap {p}->{r}")
        if xs and xs[-1][1]+20>945: f.append("home late")
        return f
    return q,g
@task
def bash():
    q="""Write a bash script that takes a folder as its argument and renames every .jpg and .JPG in it (not in subfolders) to YYYY-MM-DD_NNN.jpg, where the date is the file's modification date and NNN counts from 001 for each date, oldest first. File names may have spaces. It must never overwrite a file, and running it twice must not change anything the second time. Only the script, please."""
    def g(t):
        d=tempfile.mkdtemp(); s=os.path.join(d,"s.sh"); open(s,"w").write(code(t,"bash","sh","shell")); p=os.path.join(d,"my pics"); os.makedirs(p+"/sub")
        def mk(n,when,txt): open(f"{p}/{n}","w").write(txt); subprocess.run(["touch","-d",when,f"{p}/{n}"])
        mk("b one.jpg","2026-05-02 10:00","b"); mk("a.JPG","2026-05-02 12:00","a"); mk("z.jpg","2026-05-02 08:00","z"); mk("c  d.jpg","2026-06-01 09:00","c"); mk("notes.txt","2026-05-02","n"); mk("sub/x.jpg","2026-05-02","x")
        want={"2026-05-02_001.jpg":"z","2026-05-02_002.jpg":"b","2026-05-02_003.jpg":"a","2026-06-01_001.jpg":"c"}
        see=lambda:{n:open(f"{p}/{n}").read() for n in os.listdir(p) if n.lower().endswith(".jpg")}
        try: o=sh(["bash",s,p])
        except Exception as e: return [str(e)[:80]]
        f=[] if see()==want else [f"first run: {sorted(see())} {o[1][:100]}"]
        x=see()
        try: sh(["bash",s,p])
        except Exception as e: return f+["second hangs"]
        if see()!=x: f.append(f"second run changed: {sorted(see())}")
        if not os.path.exists(p+"/sub/x.jpg"): f.append("subfolder touched")
        return f
    return q,g
@task
def js():
    q="""Write a JavaScript function splitBill(total, people) for my tip page. total is in dollars like 100.00, people is a list of {name, share} where share is a weight (1 = normal, 0.5 = a child). Return a list of {name, amount} with amounts in dollars rounded to cents that add up to exactly the total. Leftover cents go to the people with the largest lost fraction, ties to whoever comes first. Throw an Error for an empty list, a negative total or a share that isn't above 0. Only the code."""
    def g(t):
        c=code(t,"javascript","js")+"""
;const out=[];const chk=(n,f)=>{try{if(!f())out.push(n)}catch(e){out.push(n+': '+e.message)}};
const am=(t,s)=>splitBill(t,s.map((x,i)=>({name:'p'+i,share:x}))).map(x=>Number(x.amount));
const eq=(a,b)=>a.length==b.length&&a.every((x,i)=>Math.abs(x-b[i])<1e-9);
chk('thirds',()=>eq(am(100,[1,1,1]),[33.34,33.33,33.33]));
chk('child',()=>eq(am(50,[1,1,0.5]),[20,20,10]));
chk('float',()=>eq(am(0.29,[1]),[0.29]));
chk('fraction',()=>eq(am(10,[1,2,3]),[1.67,3.33,5]));
chk('1.15',()=>eq(am(1.15,[1,1]),[0.58,0.57]));
chk('tenths',()=>eq(am(1,[0.1,0.2,0.7]),[0.1,0.2,0.7]));
for(const [n,f] of [['empty',()=>splitBill(5,[])],['neg',()=>splitBill(-1,[{name:'a',share:1}])],['zero',()=>splitBill(1,[{name:'a',share:0}])]]){let ok=false;try{f()}catch(e){ok=true}if(!ok)out.push(n)}
console.log(JSON.stringify(out))"""
        o=sh(["node","-e",c.replace("export default ","").replace("export ","")]); 
        try: return json.loads(o[0].strip().split("\n")[-1])
        except Exception: return [o[1][:150]]
    return q,g
@task
def sql():
    q="""SQLite tables: customers(id, name), orders(id, customer_id, day TEXT 'YYYY-MM-DD', status), items(order_id, product, qty, price). Write one query that lists every customer, also those without orders, with the number of their orders in 2026 that weren't cancelled, what they spent on those, and the day of their last such order, the biggest spender first and then by name. Spent is 0 where there is nothing. An order may have no items. Only the query."""
    def g(t):
        d=sqlite3.connect(":memory:"); d.executescript("""create table customers(id,name);create table orders(id,customer_id,day,status);create table items(order_id,product,qty,price);
insert into customers values(1,'Ann'),(2,'Bo'),(3,'Cy'),(4,'Di');
insert into orders values(1,1,'2026-02-01','sent'),(2,1,'2026-03-01','sent'),(3,1,'2026-04-01','cancelled'),(4,2,'2025-12-31','sent'),(5,3,'2026-12-31','open'),(6,1,'2026-05-01','sent');
insert into items values(1,'a',2,5),(1,'b',1,3),(2,'a',1,5),(3,'a',9,9),(4,'a',5,5),(5,'c',2,20);""")
        try: r=[tuple(x) for x in d.execute(code(t,"sql","sqlite"))]
        except Exception as e: return [str(e)]
        r=[x[-4:] for x in r]; want=[("Cy",1,40,"2026-12-31"),("Ann",3,18,"2026-05-01"),("Bo",0,0,None),("Di",0,0,None)]
        return [] if r==want else [str(r)]
    return q,g
@task
def notes():
    q="""Turn these notes into a table with columns Item, Who, Due, Cost, and under it the total cost and who has the most to do.

- venue deposit 300, Priya pays it before the 5th Feb
- cake: Tom (was 85, baker says 95 now), pick up 13 Feb
- flowers 60 - Priya, 12 Feb
- music, Jonas does it himself, free, playlist by 10 Feb
- chairs from the church: 2 each, we need 45. Tom collects them 13 Feb. actually make that 50
- photographer dropped out, skip
- invitations Priya, sent already, they were 41"""
    def g(t): return must(t,"300","95","60","100","41","596","priya")+mustnt(t,r"\| *85\b",r"\| *\$?90\b")
    return q,g
@task
def rota():
    q="""Make a rota for Monday to Friday, one person each day, from Ada, Ben, Cleo and Dan. Ada can't do Monday or Friday. Ben can only do Wednesday or Friday. Cleo does exactly two days, not next to each other. Dan can't work the day after Ada. Everyone does at least one day. Give all rotas that work, one per line like "Mon X, Tue X, ...", and say how many there are."""
    import itertools
    ok=set()
    for r in itertools.product("ABCD",repeat=5):
        if set(r)!=set("ABCD") or r[0]=="A" or r[4]=="A" or any(r[i]=="B" for i in(0,1,3)) or r.count("C")!=2: continue
        c=[i for i in range(5) if r[i]=="C"]
        if c[1]-c[0]==1 or any(r[i]=="A" and r[i+1]=="D" for i in range(4)): continue
        ok.add(r)
    def g(t):
        got=set()
        for l in t.replace("*","").split("\n"):
            m=re.findall(r"(?:mon|tue|wed|thu|fri)\w*:?\s+(ada|ben|cleo|dan)",l.lower())
            if len(m)==5: got.add(tuple(x[0].upper() for x in m))
        f=[]
        if got-ok: f.append(f"wrong ones {len(got-ok)}")
        if ok-got: f.append(f"missing {len(ok-got)} of {len(ok)}")
        return f
    return q,g
@task
def email():
    q="""Make this email friendlier and half as long, but keep every fact and every question:

"Hello. As I already said, the delivery of the 12 desks that was to come on 4 March came on 9 March and two of the desks have scratches on the top, one has a missing leg. I want to know when the replacement leg comes, whether you take back the two scratched ones or give a discount, and if it is a discount how much. Also the invoice 20417 says 13 desks, and it must be 12. I don't pay it until that is right. Also our address has changed since 1 March, it is 8 Quay Street now and not 21 Harbor Road, and the invoice has the old one. Regards, M. Lind" """
    def g(t): return must(t,"12","4 march|march 4","9 march|march 9","two|2 ","leg","discount","how much|what discount|what size|what amount|how big|what percentage|what would","20417","13","8 quay","lind")+(["too long"] if len(t.split())>115 else [])
    return q,g
@task
def phones():
    q="""Which of these plans is cheapest for me over 24 months, and by how much is it cheaper than the second? I need 2 lines and about 12 GB each a month, and I keep my phones.
A: $35 a line a month, 10 GB, each extra GB $3. Second line half price.
B: $50 a line a month, unlimited, $120 off in total if you stay for 24 months, activation $30 a line.
C: first 6 months $20 a line, then $48 a line, 15 GB.
D: $29 a line, 8 GB, extra GB $2, autopay takes $2 a line off."""
    # A: 24*(35+17.5+12)=1548; B:2400-120+60=2340; C:2*(120+864)=1968; D:24*2*(29+8)=1776 or 1680
    def g(t): return must(t,"1,548|1548","132|228","1,776|1776|1,680|1680","2,340|2340","1,968|1968")
    return q,g
@task
def menu():
    q="""Plan three dinners for four people: Tom is vegetarian, Ida can't have gluten, Max is allergic to nuts and sesame, and I don't like mushrooms. One dish for everybody each evening, no cooking twice. 45 minutes at most. Use up 500 g of red lentils, a cauliflower and a block of feta over the three. List for each: name, ingredients with amounts, time."""
    def g(t):
        f=must(t,"lentil","cauliflower","feta")
        ing="\n".join(l for l in low(t).split("\n") if not re.search(r"\b(no|without|free|avoid|instead|not|skip|omit|safe)\b",l))
        for w in("chicken","beef","bacon","fish sauce","worcestershire","anchov","tahini","sesame","peanut","almond","cashew","walnut","pine nut","mushroom","couscous","bulgur","orzo","pita","naan","parmesan"):
            if w in ing: f.append("has "+w)
        if "soy sauce" in low(t) and not re.search("tamari|gluten-free soy",low(t)): f.append("soy sauce")
        if re.search(r"(stock|broth|bouillon)",ing) and "gluten" not in low(t): f.append("stock unmarked")
        g=[int(x) for x in re.findall(r"(\d+) ?g(?:rams)?\)?[^\n]{0,25}lentil",low(t))]
        if g and sum(g)!=500: f.append(f"lentils {g}")
        return f
    return q,g
@task
def zones():
    q="""I'm in Denver. I want a 60 minute call with Lena in Berlin, Kenji in Tokyo and Zoe in Auckland in the week of 18 January 2027. Everyone should be between 7:00 and 22:00 where they are, for the whole call. Which starting times work, on the full or half hour, in Denver time, and what time is it for each of them then? If none works, say so and give the time that is least bad and why."""
    # Denver UTC-7, Berlin +1, Tokyo +9, Auckland +13. Denver d: Berlin d+8, Tokyo d+16, Auckland d+20. 
    def g(t):
        ok=[]
        for h in range(48):
            m=h*30
            if all(420<=(m+o*60)%1440 and (m+o*60)%1440+60<=1320 for o in(0,8,16,20)): ok.append(m)
        if ok: return must(t,*[f"{m//60}:{m%60:02d}" for m in ok])
        return must(t,"none|no time|no start|doesn't work|isn't a|isn't any|there is no|not possible|impossible|no single|no slot")
    return q,g
@task
def compare():
    q="""Two reports about the same pump. Make a list of every point where they contradict each other, and nothing else.

Report 1 (2 May): Pump P-7, installed in 2018, serves halls A and B. Running hours 14,200. Seal replaced in March. Vibration 4.1 mm/s, limit 4.5. Oil changed at 12,000 hours. Noise normal. Next service at 16,000 hours or in November, whichever is first. Checked by R. Sato.
Report 2 (9 May): Pump P-7, installed in 2018, serves halls A, B and C. Running hours 14,090. Seal is the original one. Vibration 4.3 mm/s, limit 4.5. Oil changed at 12,000 hours. A whine can be heard at start. Next service at 16,000 hours. Checked by M. Ruiz."""
    def g(t): return must(t,"14,090|14090","seal","hall","november")+mustnt(t,r"(?m)^\s*(?:[-*\d.]+|\|)[^\n]*(?:checked by|inspector)",r"(?m)^\s*(?:[-*\d.]+|\|)[^\n]*oil ch")
    return q,g
@task
def puzzle():
    q="""Five friends finished a race, no ties. Ola wasn't first or last. Pim finished right behind Quin. Ray finished before Ola but after Sid. Quin wasn't first. Sid wasn't first either... no wait, Sid was first. Ola finished ahead of Pim. Who finished where? If there is more than one answer, give them all."""
    import itertools
    sol=[p for p in itertools.permutations("OPQRS") if p[0]=="S" and p.index("O") not in(0,4) and p.index("P")==p.index("Q")+1 and p.index("S")<p.index("R")<p.index("O")<p.index("P")]
    def g(t): return [] if len(sol)==1 and re.search(r"sid.*ray.*ola.*quin.*pim",low(t),re.S) and not re.search(r"(second|two|other) (answer|solution)s? (is|are|possible)",low(t)) else ["order"]
    return q,g
@task
def meds():
    q="""My father leaves hospital with this list, make me a clear daily timetable, clock times, he gets up at 7:00, eats at 8:00, 13:00 and 19:00 and goes to bed at 22:30.
- Omeprazole 20 mg once a day, 30 minutes before breakfast
- Amoxicillin 500 mg every 8 hours for 7 days, started today at 14:00
- Metformin 500 mg twice a day with breakfast and dinner
- Iron tablet once a day, at least 2 hours away from food and from omeprazole
- Ibuprofen only if needed, with food, 3 a day at most
Also tell me what day and time the last amoxicillin is, if today is Saturday 2 January 2027."""
    # 21 doses: 2 Jan 14:00 + 20*8h = 160h -> 9 Jan 06:00
    def g(t): return must(t,"7:30","14:00|2:00 pm|2 pm","22:00|10:00 pm|10 pm","6:00","9 january|january 9|9 jan|jan 9")+([] if re.search(r"(10:[0-5]\d|11:00|15:[0-5]\d|16:[0-5]\d|17:00|21:[0-5]\d|22:[0-3]\d)[^\n]*iron",low(t)) or re.search(r"iron[^\n]*(10:[0-5]\d|11:00|15:[0-5]\d|16:[0-5]\d|17:00|21:[0-5]\d|22:[0-3]\d)",low(t)) else ["iron time"])
    return q,g
@task
def regex():
    q="""Give me one regular expression for grep -E that matches lines holding a valid 24 hour time such as 07:05 or 23:59 (always two digits each) standing on its own, so not 24:00, 7:05, 12:60, 112:30 or 12:305. 12:30:15 shouldn't match either. Only the expression."""
    def g(t):
        e=code(t).strip().strip("`").strip()
        e=re.sub(r"^grep -\w+ ","",e).strip()
        if e[:1] and e[0] in "'\"": e=e[1:].rsplit(e[0],1)[0]
        f=[]
        for l,w in(("07:05",1),("at 23:59.",1),("(00:00)",1),("24:00",0),("7:05",0),("12:60",0),("112:30",0),("12:305",0),("12:30:15",0),("from 08:00 to 09:30",1)):
            r=sh(["grep","-E","-e",e],l+"\n")
            if (r[2]==0)!=bool(w): f.append(l)
        return f
    return q,g
if __name__=="__main__":
    print(len(T),[ (k, v[1]("") and len(v[1](""))) for k,v in T.items()])
