"""Every part of Windows that really gets loaded, planted beside the program as nonsense, one at a time.
Usage: python tools/check-planted.py <scratch folder>"""
import subprocess,os,shutil,struct,sys,time
from concurrent.futures import ThreadPoolExecutor
here=os.path.abspath(sys.argv[1]); os.makedirs(here,exist_ok=True); wall=here+'\\wall.bmp'; pics=os.path.normpath(os.path.join(os.path.dirname(os.path.abspath(__file__)),r'..\docs\pictures'))
open(wall,'wb').write(b'BM'+struct.pack('<IHHI',54+64*64*4,0,0,54)+struct.pack('<IiiHHIIiiII',40,64,64,1,32,0,0,0,0,0,0)+bytes((70,60,40,255))*4096)
exe=(os.environ.get("TIDE_EXE") or os.path.join(os.path.dirname(os.path.abspath(__file__)),r'..\target\release\tide.exe')); pic=next(f for f in os.listdir(pics) if f.lower().endswith(('.jpg','.png')))
os.environ['TIDE_WORLD']='C:\\=System=1=2'
# A sound, a PDF and a font, too: each brings parts of Windows with it.
made=here+'\\made'; os.makedirs(made,exist_ok=True)
open(made+'\\tone.wav','wb').write(b'RIFF'+struct.pack('<I4s4sIHHIIHH4sI',36+8000,b'WAVE',b'fmt ',16,1,1,8000,8000,1,8,b'data',8000)+bytes([128]*8000))
def pdf():
    o=[b'<</Type/Catalog/Pages 2 0 R>>',b'<</Type/Pages/Kids[3 0 R]/Count 1>>',b'<</Type/Page/Parent 2 0 R/MediaBox[0 0 99 99]>>']; b=b'%PDF-1.4\n'; at=[]
    for n,x in enumerate(o): at.append(len(b)); b+=b'%d 0 obj'%(n+1)+x+b'endobj\n'
    return b+b'xref\n0 4\n0000000000 65535 f \n'+b''.join(b'%010d 00000 n \n'%i for i in at)+b'trailer<</Size 4/Root 1 0 R>>\nstartxref\n%d\n%%%%EOF'%len(b)
open(made+'\\page.pdf','wb').write(pdf()); shutil.copy(r'C:\Windows\Fonts\arial.ttf',made+'\\face.ttf')
look=['go '+made]+[x for f in ('tone.wav','page.pdf','face.ttf') for x in ('wait 400','pick '+f)]+['wait 400','pick tone.wav','wait 400','run play','wait 400']
args=['--still','900x600@1',wall]+look+['go '+pics,'wait 300','pick '+pic,'wait 600','setup look','wait 200','reader','say ran']
os.environ['TIDE_STORE']=here+'\\s'
p=subprocess.Popen([exe]+args+['wait 60000'],stdout=subprocess.DEVNULL); time.sleep(4)
m=subprocess.run(['powershell','-NoProfile','-c',f'(Get-Process -Id {p.pid}).Modules.FileName'],text=True,stdout=subprocess.PIPE).stdout.split('\n'); ended=p.poll(); p.kill()
if ended is not None: sys.exit(f'it ended by itself, with {ended:#x}')
m=sorted({os.path.basename(x.strip()).lower() for x in m if x.strip().lower().endswith(('.dll','.drv'))}); print(len(m),'parts loaded')
if len(m)<30: sys.exit('too few to mean anything')
def one(d):
    f=f'{here}\\t\\{d}'; os.makedirs(f,exist_ok=True); shutil.copy(exe,f+r'\tide.exe'); open(f'{f}\\{d}','w').write('not a program')
    env=dict(os.environ,TIDE_STORE=f+r'\s')
    try: r=subprocess.run([f+r'\tide.exe']+args,env=env,capture_output=True,timeout=40); ok=b'ran:' in r.stdout and pic.encode() in r.stdout
    except subprocess.TimeoutExpired: ok=False
    return d,ok
with ThreadPoolExecutor(10) as e: r=list(e.map(one,m))
bad=[d for d,ok in r if not ok]
print('taken from beside the program:',bad)
sys.exit(bool(bad))
