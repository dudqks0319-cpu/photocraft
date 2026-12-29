"""Run with the CLI path and an astronaut.png fixture. Write only inside a new test folder."""
import subprocess as sp, json,sys,tempfile
from pathlib import Path
from PIL import Image
photo=Path(sys.argv[2]).resolve(strict=True)
r=Path(tempfile.mkdtemp(prefix="photocraft-photo-qa-",dir=photo.parent))
print("Output",r)
cli=sys.argv[1]
cases={}
stroke=dict(points=[[180,113],[194,120],[218,111]],size=22)
for tool in ['pencil','stroke','spotHealing','healingBrush','cloneStamp','blur','sharpen','dodge','burn']:
    cases[tool]=[('paint.'+tool,dict(stroke,source=[70,68]) if tool in ('healingBrush','cloneStamp') else stroke)]
cases['erase']=[('paint.stroke',dict(stroke,erase=True))]
for cmd,p in [('colorBalance',dict(midtones=[15,-25,12])),('hueSaturation',dict(hue=30,saturation=-20)),('exposure',dict(exposure=0.5)),('vibrance',dict(vibrance=45))]:
    cases[cmd]=[('image.adjustments.'+cmd,p)]
for tool,params in [('subject',{}),('object',dict(rect=[140,10,176,190])),('brush',stroke),('quick',stroke),('lasso',dict(points=[[144,60],[242,15],[292,149],[190,160]])),('magneticLasso',dict(points=[[144,60],[242,15],[292,149],[190,160]])),('rect',dict(x=120,y=15,width=170,height=172))]:
    cases[tool]=[('select.'+tool,params),('edit.fill',dict(color='#00ff00'))]
cases['refine']=[cases['rect'][0],('select.refineEdge',dict(radius=5,output='selection')),cases['rect'][1]]
cases['copy']=[cases['rect'][0],('edit.copy',{}),('edit.paste',{}),('edit.transform',dict(dx=50,dy=35,scaleX=80,scaleY=80,rotate=15))]
cases['layerCopy']=[cases['rect'][0],('layer.new.layerViaCopy',{}),('edit.transform',dict(dx=35,dy=10))]
cases['crop']=[('image.crop',dict(x=25,y=25,width=350,height=295))]
cases['undoRedo']=cases['pencil']+[('edit.undo',{}),('edit.redo',{})]
cases['undo']=cases['pencil']+[('edit.undo',{})]
requested = set(sys.argv[3:]) or set(cases)
unknown = requested - cases.keys()
if unknown:
    raise SystemExit(f"Unknown checks: {sorted(unknown)}")
if 'undoRedo' in requested:
    requested.add('pencil')
failed=[]
for k,steps in cases.items():
    if k not in requested:continue
    dest=r/(k+'.png')
    args=[cli,'run',str(photo)]
    for cmd,p in steps:args+=['--cmd',cmd,'--params',json.dumps(p)]
    res=sp.run(args+['--out',str(dest)],capture_output=True,text=True,timeout=60)
    if res.returncode:
        print(k,'ERROR',res.stderr[-320:],flush=True);failed.append(k);continue
    im=Image.open(dest).convert('RGBA')
    orig=Image.open(photo).convert('RGBA')
    if k=='crop':ok=im.size==(350,295)
    elif k=='undoRedo':ok=im.tobytes()==Image.open(r/'pencil.png').convert('RGBA').tobytes()
    else:ok=(im.tobytes()!=orig.tobytes())==(k!='undo')
    print(k,'PASS' if ok else 'FAIL',im.size,flush=True)
    if not ok:failed.append(k)
print('failures',failed)
sys.exit(bool(failed))
