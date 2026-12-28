from playwright.sync_api import sync_playwright
from PIL import Image
from pathlib import Path
from tempfile import TemporaryDirectory
with TemporaryDirectory() as d,sync_playwright() as pw:
 b=pw.chromium.launch(args=['--no-sandbox'])
 p=b.new_page()
 errors=[]
 p.on("pageerror",lambda e: errors.append(str(e)))
 p.set_default_timeout(3500)
 p.goto(Path(__file__).with_name("studio.html").resolve().as_uri())
 def click(t):p.get_by_text(t,exact=True).first.click()
 def load(color):
  Image.new('RGB',(300,200),color).save(d+'/in.png')
  p.set_input_files('#file',d+'/in.png')
  p.wait_for_function('base && base.getContext("2d").getImageData(0,0,1,1).data[0]==='+str(color[0]))
 def line(*pts):
  r=p.locator('#c').bounding_box()
  for i,(x,y) in enumerate(pts):
   p.mouse.move(r['x']+x,r['y']+y,steps=5 if i else 1)
   if not i:p.mouse.down()
  p.mouse.up()
 def save(t):
  with p.expect_download() as dl:click(t)
  return Image.open(dl.value.path()).convert('RGBA')
 p.on('dialog',lambda x:x.accept())
 load((180,90,80));line((30,30),(100,120))
 assert save('선택 부분 PNG 저장').size==(70,90)
 click('네모 선택 중 · 자유 선택으로 변경');line((10,10),(110,10),(10,110))
 a=save('선택 부분 PNG 저장');assert a.getpixel((90,90))[3]==0 and a.getpixel((15,15))[3]==255
 click('보관함에 담기');load((90,140,155));p.locator('#shelf button').click()
 assert save('PNG 저장').getpixel((115,65))[0]==180
 click('색 맞춤');line((115,65));line((10,10))
 assert 90<save('PNG 저장').getpixel((115,65))[0]<180
 click('주변색에 맞추기');click('합성 확정')
 assert 90<save('PNG 저장').getpixel((115,65))[0]<180
 click('연필');line((20,30),(200,30));assert save('선만 PNG 저장').getbbox()
 click('실행 취소');assert not save('선만 PNG 저장').getbbox()
 click('다시');assert save('선만 PNG 저장').getbbox()
 click('밝기·대비');p.locator('input[type=range]').first.press('End')
 assert save('PNG 저장').getpixel((10,10))[0]>120
 assert not errors,errors
 print('PASS chromium PNG, lasso alpha, shelf, paste, sample, surround, commit, pencil, undo/redo, brightness')
