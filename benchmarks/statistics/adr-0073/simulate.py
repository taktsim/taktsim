"""ADR-0073's trials: which search fits a line to measured days, how sure the fitted
values are, how it is noticed that the checks cannot tell two values apart, and how often
the verdict is right. `results.txt` has what it printed with taktsim 0.5.0.

The line is ``line.yaml`` beside this file: two stations, a rack between them, and one kind
of stop on each. Six values are fitted: two cycle times, and how often and how long each
stop comes. "Measured" days are runs of the line with its true values and with seeds that no
fit uses, so the truth is known. Every seed is fixed below. This is a sketch of the method
in Python, not the code of taktsim.

Needs numpy and scipy, and `taktsim` on the PATH. Four runs at a time:

    python3 -I simulate.py versus 12     # about 6 minutes
    python3 -I simulate.py sure 60       # about 13 minutes; the `idle` cases three times over, with other seeds
    python3 -I simulate.py verdict 60    # about 4 minutes
    python3 -I simulate.py lines 40      # about 6 minutes: the 20 lines a fit has to find again, and 20 more

`lines.csv` has those lines and 180 more: the true times of each station and where the fit
starts. It was written by `simulate.py table 200`.
"""
import json,math,os,shutil,subprocess,sys,tempfile
from collections import Counter
from multiprocessing import Pool
import numpy as np
from scipy import stats
HERE=os.path.dirname(os.path.abspath(__file__)); BIN='taktsim'
P=[('cut.cycle_time.mean',38.,'s'),('weld.cycle_time.mean',42.,'s'),('cut.stops.jam.every.running_time.mean',1500.,'s'),
   ('cut.stops.jam.duration.mean',180.,'s'),('weld.stops.torch.every.running_time.mean',3000.,'s'),('weld.stops.torch.duration.mean',360.,'s')]
RICH=[('throughput(sink)',{}),('stops(cut)',{'stop':'jam'}),('stop_length(cut)',{'stop':'jam','statistic':'mean'}),
 ('stops(weld)',{'stop':'torch'}),('stop_length(weld)',{'stop':'torch','statistic':'mean'}),('state_shares(cut)',{'state':'busy'}),('state_shares(weld)',{'state':'busy'})]
POOR=RICH[:5]                                  # five checks for six values
SAME=POOR+[('state_shares(cut)',{'state':'down'})]  # six, but the sixth says what two others say
RARE=np.array([38,42,5500,180,5500,360.])      # about 8 stops a day and station
LO,HI=math.log(.5),math.log(2)   # `within: [0.5, 2]`
class Run:
    def __init__(s,threads=1,line=HERE+'/line.yaml',values=P): s.d=tempfile.mkdtemp(dir=os.environ.get('TMPDIR')); s.n=0; s.t=threads; s.line=line; s.values=values
    def __call__(s,vals,seeds,metrics):
        s.n+=1
        a=[BIN,'run',s.line,'--seed',seeds,'--no-traces','--store',s.d+'/s','--format','json','--threads',str(s.t)]
        for (p,_,u),v in zip(s.values,vals): a+=['--set',f'components.{p}={v:.6f}{u}']
        r=subprocess.run(a,capture_output=True,text=True)
        if r.returncode: raise RuntimeError(r.stderr[-600:])
        d=json.loads(r.stdout); out=[]
        for name,lab in metrics:
            m=next(m for m in d['metrics'] if m['name']==name)
            v=next(v for v in m['values'] if all(v.get('labels',{}).get(k)==x for k,x in lab.items()))
            out.append([np.nan if x is None else x for x in v['per_replication']['values']])
        shutil.rmtree(s.d+'/s',ignore_errors=True)
        return np.array(out,float)
def obj(sim,Y):
    n=np.sum(~np.isnan(sim),1);p=np.sum(~np.isnan(Y),1)
    sm,ym=np.nanmean(sim,1),np.nanmean(Y,1)
    se=np.sqrt(np.nanvar(Y,1,ddof=1)/p+np.nanvar(sim,1,ddof=1)/n)
    return sm-ym,se
def score(sim,Y): g,se=obj(sim,Y); return float(np.sqrt(np.mean((g/se)**2)))
def gn(run,start,Y,metrics,seeds='1..20',h=0.1,lo=math.log(.5),hi=math.log(2),maxit=12,tol=0.1,log=None):
    k=len(start);x=np.zeros(k);S=lambda x:run(start*np.exp(x),seeds,metrics)
    sim=S(x);hist=[(run.n,score(sim,Y))];lam=1e-3
    for it in range(maxit):
        g,se=obj(sim,Y);r=g/se
        J=np.empty((len(metrics),k))
        for j in range(k):
            e=np.zeros(k);e[j]=h if x[j]+h<=hi else -h
            J[:,j]=(np.nanmean(S(x+e),1)-np.nanmean(sim,1))/e[j]/se
        best=None
        for _ in range(6):
            A=J.T@J; step=-np.linalg.solve(A+lam*np.eye(k),J.T@r)
            step=np.clip(step,-.5,.5); new=np.clip(x+step,lo,hi)
            s2=S(new); 
            if np.sum((obj(s2,Y)[0]/se)**2)<np.sum(r**2)+1e-9: best=(new,s2);lam=max(lam/10,1e-6);break
            lam=max(lam*10,1e-2)
        if best is None: break
        moved=np.sum((J@(best[0]-x))**2)
        x,sim=best;hist.append((run.n,score(sim,Y)))
        if moved<tol**2: break
    return x,sim,J,hist
def cov(J,sim,Y,ridge=1e-6):
    """Sandwich: each measured day and each run moves the answer by H*(its residual)."""
    g,se=obj(sim,Y);k=J.shape[1]
    H=np.linalg.solve(J.T@J+ridge*np.eye(k),J.T)
    def part(M):
        D=(M-np.nanmean(M,1,keepdims=True));cnt=np.sum(~np.isnan(M),1,keepdims=True);n=M.shape[1]
        D=np.nan_to_num(D)*n/cnt/se[:,None];I=H@D; return I@I.T/(n*(n-1))
    return part(Y),part(sim)

# --- versus: Evaluations each search needs to reach a fit as good as the steps' one. Ten cases.
CAP=150
class Done(Exception): pass
def versus_case(i):
    rng=np.random.default_rng(100+i);run=Run(1);true=np.array([p[1] for p in P])
    Y=run(true,f'{1000+20*i}..{1009+20*i}',RICH)
    start=true*np.exp(rng.uniform(-.4,.4,len(P)))
    run.n=0;x,sim,J,h=gn(run,start,Y,RICH);res={'steps':h}
    def traced():
        run.n=0;tr=[];best=[9e9]
        def f(z):
            z=np.clip(z,LO,HI);v=score(run(start*np.exp(z),'1..20',RICH),Y)
            best[0]=min(best[0],v);tr.append((run.n,best[0]))
            if run.n>=CAP: raise Done
            return v
        return f,tr
    k=len(P)
    f,tr=traced()
    from scipy.optimize import minimize
    try:
        sx=np.vstack([np.zeros(k),.25*np.eye(k)]);minimize(f,np.zeros(k),method='Nelder-Mead',options={'initial_simplex':sx,'adaptive':True,'maxfev':CAP})
    except Done: pass
    res['nelder-mead']=tr
    f,tr=traced()
    try: # CMA-ES, Hansen's defaults
        n=k;lam=4+int(3*math.log(n));mu=lam//2;w=np.log(mu+.5)-np.log(np.arange(1,mu+1));w/=w.sum();me=1/np.sum(w**2)
        cc=(4+me/n)/(n+4+2*me/n);cs=(me+2)/(n+me+5);c1=2/((n+1.3)**2+me);cm=min(1-c1,2*(me-2+1/me)/((n+2)**2+me));d=1+2*max(0,math.sqrt((me-1)/(n+1))-1)+cs
        ps=pc=np.zeros(n);C=np.eye(n);s=.25;m=np.zeros(n);chi=math.sqrt(n)*(1-1/(4*n)+1/(21*n*n))
        while True:
            D,B=np.linalg.eigh(C);D=np.sqrt(np.maximum(D,1e-12));z=rng.standard_normal((lam,n));y=(z*D)@B.T;X=m+s*y
            o=np.argsort([f(q) for q in X])[:mu];yw=w@y[o];m=m+s*yw
            ps=(1-cs)*ps+math.sqrt(cs*(2-cs)*me)*(B@((B.T@yw)/D));hs=np.linalg.norm(ps)/chi<1.4+2/(n+1)
            pc=(1-cc)*pc+hs*math.sqrt(cc*(2-cc)*me)*yw
            C=(1-c1-cm)*C+c1*np.outer(pc,pc)+cm*(y[o].T*w)@y[o];s*=math.exp((cs/d)*(np.linalg.norm(ps)/chi-1))
    except Done: pass
    res['cma-es']=tr
    f,tr=traced()
    try: # Bayesian: Gaussian process (Matern 5/2, one length per value) on log score, expected improvement
        from scipy.stats import qmc,norm
        X=LO+(HI-LO)*qmc.Sobol(k,seed=i).random(16);X=X[:2*k+1];X=np.vstack([np.zeros(k),X]);y=[math.log(f(q)) for q in X]
        def K(A,B,l): 
            r=np.sqrt(np.maximum(((A[:,None]/l-B[None]/l)**2).sum(-1),1e-18))*math.sqrt(5);return (1+r+r*r/3)*np.exp(-r)
        l=np.ones(k)
        while True:
            Yc=np.array(y);mu,sd=Yc.mean(),Yc.std();t=(Yc-mu)/sd
            def nll(p):
                L=np.linalg.cholesky(K(X,X,np.exp(p[:k]))+(math.exp(p[k])+1e-6)*np.eye(len(X)));a=np.linalg.solve(L,t)
                v=a@a/len(t);return len(t)/2*math.log(v)+np.log(np.diag(L)).sum()+.05*np.sum(p[:k]**2)
            if len(y)%5==0 or len(y)<20: o=minimize(nll,np.append(np.log(l),-6),method='L-BFGS-B',bounds=[(-2,3)]*k+[(-12,0)],options={'maxiter':30});l=np.exp(o.x[:k]);nz=math.exp(o.x[k])
            Kx=K(X,X,l)+(nz+1e-6)*np.eye(len(X));Ki=np.linalg.inv(Kx);v=t@Ki@t/len(t);b=X[np.argmin(t)]
            C=np.vstack([rng.uniform(LO,HI,(2000,k)),np.clip(b+rng.normal(0,.1,(1000,k)),LO,HI),np.clip(b+rng.normal(0,.02,(1000,k)),LO,HI)])
            Ks=K(C,X,l);m=Ks@Ki@t;s=np.sqrt(np.maximum(v*(1-np.einsum('ij,jk,ik->i',Ks,Ki,Ks)),1e-12));u=(t.min()-m)/s
            q=C[np.argmax(s*(u*norm.cdf(u)+norm.pdf(u)))];X=np.vstack([X,q]);y.append(math.log(f(q)))
    except Done: pass
    res['bayesian']=tr
    shutil.rmtree(run.d);return res
def versus(N):
    with Pool(4) as p: R=p.map(versus_case,range(N),chunksize=1)
    for m in R[0]:
        row=[]
        for lim in (2,1,.5):
            a=[next((n for n,v in r[m] if v<=lim),None) for r in R]; row.append((sum(q is not None for q in a),sorted(q if q is not None else 999 for q in a)[N//2]))
        print(f'{m:12}',' '.join(f'score<={l}: {c}/{N}, median after {q}' for l,(c,q) in zip((2,1,.5),row)),'| final median',round(float(np.median([r[m][-1][1] for r in R])),2))

# --- sure: How often the stated 95 % interval of a fitted value holds the true one, and how much a value's uncertainty grows because the other values are free too.
def growth(J):
    """Of each value: its standard error with the others free, over that with the others known.
    It is |J_i| / |what is left of J_i after the other columns|: 1 if no other value does the
    same to the checks, without end if others can make up for it wholly. No scale of the data
    and no bound is in it. A value to which no check reacts has no growth: infinite too."""
    k=J.shape[1];out=[]
    for i in range(k):
        o=np.delete(J,i,1);q,rr=np.linalg.qr(o/np.maximum(np.linalg.norm(o,axis=0),1e-300));n=np.linalg.norm(J[:,i])
        left=J[:,i]-q@(q.T@J[:,i]);l=np.linalg.norm(left)
        out.append(n/l if l>1e-9*n and n>0 else np.inf)
    return np.array(out)
def ends(run,start,x,half,sim,J,Y,M,seeds,lo=LO,hi=HI):
    """The ends of each interval, as logarithms of the factor. Where the line stops answering, the
    slope at the fit says too much. So each value is also run at both limits of `within`, and
    the change of the checks is read back with the fit's own equations: if it says that the value
    moved by no more than the half-width, or by less than a quarter of the way, that limit is not
    ruled out and the interval goes to it. Where they read so little of the way, they do not hold."""
    k=len(x);se=obj(sim,Y)[1];H=np.linalg.solve(J.T@J+1e-6*np.eye(k),J.T);a,b=x-half,x+half
    for i in range(k):
        for q,end in ((lo,a),(hi,b)):
            if (end[i]<=q) if q==lo else (end[i]>=q): continue
            z=x.copy();z[i]=q;d=(np.nanmean(run(start*np.exp(z),seeds,M),1)-np.nanmean(sim,1))/se
            if abs(H[i]@d)<=half[i] or (H[i]@d)/(q-x[i])<.25: end[i]=q
    return a,b
def told(J,a,b,x,lo=LO,hi=HI):
    if growth(J).max()>10: return 'no model: growth'
    if ((a<=lo)&(b>=hi)).any(): return 'no model: interval'
    return 'at_bound' if (a<=lo).any() or (b>=hi).any() or (x<=lo).any() or (x>=hi).any() else 'free'
def sure_case(a):
    i,kind,days=a;M={'poor':POOR,'same':SAME,'idle':IDLE}.get(kind,RICH)
    if kind=='idle': return idle_case(i,days)
    rng=np.random.default_rng(5000+i);run=Run(1);true=RARE if kind=='rare' else np.array([p[1] for p in P])
    Y=run(true,f'{10000+40*i}..{10000+40*i+days-1}',M)
    start=true*np.exp(rng.uniform(-.25,.25,len(P)));run.n=0
    # Each case has seeds of its own for the search: with the same for all, one draw of them would move every case alike.
    return fitted_case(run,kind,true,start,Y,M,f'{100000+20*i}..{100019+20*i}',days)
def fitted_case(run,kind,true,start,Y,M,seeds,days):
    x,sim,J,h=gn(run,start,Y,M,seeds=seeds);n=run.n
    c=cov(J,sim,Y);half=stats.t.ppf(.975,days-1)*np.sqrt(np.diag(c[0]+c[1]))
    a,b=ends(run,start,x,half,sim,J,Y,M,seeds);shutil.rmtree(run.d);g=growth(J);t=np.log(true/start)
    return dict(kind=kind,err=list(x-t),half=list(half),inside=list(((a<=t)&(t<=b)).tolist()),reach=int(((a<=LO)|(b>=HI)).sum()),growth=list(g),n=n,more=run.n-n,rule=told(J,a,b,x),plain=told(J,x-half,x+half,x))
# A fast station beside a slow one, and only the slow one's checks: `cut` takes 25 s, `weld` 42 s.
IDLE=[('throughput(sink)',{}),('state_shares(weld)',{'state':'busy'}),('stops(weld)',{'stop':'torch'})]
def idle_case(i,days):
    rng=np.random.default_rng(6000+i);true=np.array([25.,42.]);run=Run(1,values=P[:2])
    Y=run(true,f'{400000+40*i}..{400000+40*i+days-1}',IDLE);start=true*np.exp(rng.uniform(-.25,.25,2));run.n=0
    return fitted_case(run,'idle',true,start,Y,IDLE,f'{500000+20*i}..{500019+20*i}',days)
def sure(N):
    with Pool(4) as p: R=p.map(sure_case,[(i,k,d) for k,d in (('rich',10),('rare',7),('idle',20),('poor',10),('same',10)) for i in ([*range(N),*range(100,100+N),*range(200,200+N)] if k=='idle' else range(N if k in('rich','rare') else N//4))],chunksize=1)
    for k in ('rich','rare','idle','poor','same'):
        S=[r for r in R if r['kind']==k];g=np.array([r['growth'] for r in S]);w=g.max(1)
        print(k,len(S),'cases; evaluations median',np.median([r['n'] for r in S]),'max',max(r['n'] for r in S),'and for the limits at most',max(r['more'] for r in S),'; largest growth of a case: least %.1f, median %.1f, most %.1f'%(w.min(),np.median(w),w.max()))
        print('  by the slopes alone:',dict(Counter(r['plain'] for r in S)),'| with the limits tried:',dict(Counter(r['rule'] for r in S)))
        if k in('rich','rare','idle'):
          e=abs(np.array([r['err'] for r in S]));h=np.array([r['half'] for r in S]);t=np.array([r['inside'] for r in S])
          for j in range(e.shape[1]): print(f'  {P[j][0]:42} growth median {np.median(g[:,j]):.1f} | interval holds truth {int(np.sum(e[:,j]<=h[:,j]))}/{len(S)}, with the limits {int(t[:,j].sum())}, median half-width {np.median(h[:,j]):.4f}, largest error {e[:,j].max():.4f}')
        if k=='idle':
          # The quarter in `ends` was chosen with the first two groups at hand; the third had no part in it.
          for g in range(3): print(f'  cases {100*g} to {100*g+N-1}:',dict(Counter(r['rule'] for r in S[g*N:(g+1)*N])))
          for r in S:
            if r['err'][0]>.1 or r['err'][0]<-.1: print(f'  cut at {math.exp(r["err"][0]):.2f} times the truth, half-width {r["half"][0]:.2f}: by the slopes {r["plain"]}, with the limits {r["rule"]}')

# --- verdict: The verdict on 60 generated lines, fitted on 20 days and judged on later ones.
REL=np.array([.05,.3,.3,.3,.3,0,0]);ABS=np.array([0,0,0,0,0,.05,.05])
def judge(sim,Y,REL=REL,ABS=ABS):
    """compare's rule (ADR-0036 §7), Welch: differs, shown within, or neither."""
    n,p=np.sum(~np.isnan(sim),1),np.sum(~np.isnan(Y),1);a,b=np.nanvar(sim,1,ddof=1)/n,np.nanvar(Y,1,ddof=1)/p
    D=abs(np.nanmean(sim,1)-np.nanmean(Y,1));T=REL*abs(np.nanmean(Y,1))+ABS
    df=np.floor((a+b)**2/(a*a/(n-1)+b*b/(p-1)));h=stats.t.ppf(1-.05/2/len(D),df)*np.sqrt(a+b)
    return np.where(D>T+h,'differs',np.where(D+h<=T,'shown','open'))
def word(*parts):
    v=np.concatenate(parts);return 'rejected' if 'differs' in v else 'partially' if 'open' in v else 'calibrated'
def verdict_case(i):
    rng=np.random.default_rng(9000+i);run=Run(1);true=np.array([p[1] for p in P])*np.exp(rng.uniform(-.1,.1,len(P)))
    Y=run(true,f'{20000+200*i}..{20019+200*i}',RICH);H=run(true,f'{20020+200*i}..{20139+200*i}',RICH)
    other=true*np.array([1,1.1,1,1,1,1]);W=run(other,f'{20140+200*i}..{20159+200*i}',RICH)
    start=true*np.exp(rng.uniform(-.25,.25,len(P)));run.n=0
    s=200000+300*i;x,sim,J,h=gn(run,start,Y,RICH,seeds=f'{s}..{s+19}');ev=run.n;v=start*np.exp(x)
    fresh=run(v,f'{s+20}..{s+219}',RICH);asis=run(start,f'{s+20}..{s+219}',RICH);shutil.rmtree(run.d)
    run=Run(1);c=cov(J,sim,Y);half=stats.t.ppf(.975,19)*np.sqrt(np.diag(c[0]+c[1]));rule=told(J,*ends(run,start,x,half,sim,J,Y,RICH,f'{s}..{s+19}'),x);shutil.rmtree(run.d)
    f=judge(fresh,Y);out={'rule':rule,'evals':ev,'err':list(np.log(v/true)),'score':score(sim,Y),'fitted':word(f)}
    for d in (5,10,20,40,80): out[f'later {d}']=word(f,judge(fresh,H[:,:d]))
    out['weld 10 % slower later, 20']=word(f,judge(fresh,W))
    out['not fitted, 20']=word(judge(asis,H[:,:20]));return out
def verdict(N):
    with Pool(4) as p: R=p.map(verdict_case,range(N),chunksize=1)
    for k in R[0]:
        if isinstance(R[0][k],str): print(f'{k:28}',dict(Counter(r[k] for r in R)))
    print('evaluations median',np.median([r['evals'] for r in R]),'max',max(r['evals'] for r in R),'score max',round(max(r['score'] for r in R),2))
    e=abs(np.array([r['err'] for r in R]))
    for j,(n,_,_) in enumerate(P): print(f'  {n:42} error: median {np.median(e[:,j]):.4f}, 90 % below {np.quantile(e[:,j],.9):.4f}, largest {e[:,j].max():.4f}')

# --- lines: The generated lines of ADR-0073 §8. `table` writes them to lines.csv, `lines` fits and judges the first ones.
def table(N):
    with open(HERE+'/lines.csv','w',newline='\n') as f:
        f.write('line,station,cycle_s,every_s,stop_s,start_cycle_s,start_every_s,start_stop_s\n')
        for i in range(N):
            rng=np.random.default_rng(7300+i)
            for m in range(2+i%4):
                t=[rng.uniform(30,60),rng.uniform(900,1800),rng.uniform(120,300)];b=[x*rng.uniform(.75,1.25) for x in t]
                f.write(f'{i},{m},'+','.join(f'{x:.4g}' for x in t+b)+'\n')
def line(i,d):
    rows=[[float(x) for x in l.split(',')] for l in open(HERE+'/lines.csv').read().split()[1:]];rows=[r for r in rows if r[0]==i]
    c=['format: "1.0"','model: {name: generated}','experiment: {type: terminating, horizon: 16h}','components:','  - {id: source, type: Source}'];flow=['source'];values=[];checks=[('throughput(sink)',{},.05,0)]
    for m,r in enumerate(rows):
        if m: c.append(f'  - {{id: r{m}, type: Buffer, capacity: 8 parts}}');flow.append(f'r{m}')
        c+=[f'  - id: m{m}','    type: Machine',f'    cycle_time: {{dist: lognormal, mean: {r[2]}s, sigma: 0.1}}','    stops:',
            f'      - {{stop: jam, every: {{running_time: {{dist: exponential, mean: {r[3]}s}}}}, duration: {{dist: lognormal, mean: {r[4]}s, sigma: 0.8}}}}']
        flow.append(f'm{m}');values+=[(f'm{m}.'+p,0,'s') for p in ('cycle_time.mean','stops.jam.every.running_time.mean','stops.jam.duration.mean')]
        checks+=[(f'stops(m{m})',{'stop':'jam'},.3,0),(f'stop_length(m{m})',{'stop':'jam','statistic':'mean'},.3,0),(f'state_shares(m{m})',{'state':'busy'},0,.05)]
    open(d,'w').write('\n'.join(c+['  - {id: sink, type: Sink}','flow:',f'  - [{", ".join(flow+["sink"])}]',''])) 
    return values,checks,np.array([x for r in rows for x in r[2:5]]),np.array([x for r in rows for x in r[5:8]])
def line_case(i):
    d=tempfile.mkdtemp(dir=os.environ.get('TMPDIR'));values,checks,true,start=line(i,d+'/line.yaml');run=Run(1,d+'/line.yaml',values)
    M=[c[:2] for c in checks];rel,ab=(np.array([c[k] for c in checks]) for k in (2,3))
    Y=run(true,f'{1000000+1000*i}..{1000019+1000*i}',M);H=run(true,f'{1000020+1000*i}..{1000099+1000*i}',M)
    run.n=0;x,sim,J,h=gn(run,start,Y,M);n=run.n;v=np.array([float(f'{q:.4g}') for q in start*np.exp(x)]);e=abs(v/true-1)
    fresh=run(v,'21..220',M);c=cov(J,sim,Y);half=stats.t.ppf(.975,19)*np.sqrt(np.diag(c[0]+c[1]))
    rule=told(J,*ends(run,start,x,half,sim,J,Y,M,'1..20'),x);shutil.rmtree(run.d);shutil.rmtree(d)
    words={};bad={}
    for k in (20,100,200):
        a,b=judge(fresh[:,:k],Y,rel,ab),judge(fresh[:,:k],H,rel,ab);w=word(a,b);words[k]='at_bound' if w=='calibrated' and rule=='at_bound' else rule if rule[:2]=='no' else w;bad[k]=[M[j][0] for j in range(len(M)) if 'shown'!=a[j] or 'shown'!=b[j]]
    return i,len(true)//3,n,e[::3].max(),max(e[1::3].max(),e[2::3].max()),growth(J).max(),score(sim,Y),words,bad
def lines(N):
    with Pool(4) as p: R=sorted(p.imap_unordered(line_case,sorted(range(N),key=lambda i:-(i%4)),chunksize=1))
    for i,k,n,c,s,g,sc,w,b in R: print(f'line {i:2}: {k} stations, {n:3} evaluations, cycle times off by {100*c:.2f} %, stops by {100*s:.1f} %, growth {g:.1f}, score {sc:.2f};',', '.join(f'{k} seeds: {x}' for k,x in w.items()),b[100] or '')
    for a in range(0,N,20):
        for k in (20,100,200): print(f'lines {a} to {min(a+20,N)-1}, judged with {k} seeds:',sum(r[3]<=.02 and r[4]<=.3 and r[7][k]=='calibrated' for r in R[a:a+20]),f'of {len(R[a:a+20])} found and calibrated')

if __name__=='__main__': {'versus':versus,'sure':sure,'verdict':verdict,'table':table,'lines':lines}[sys.argv[1]](int(sys.argv[2]))
