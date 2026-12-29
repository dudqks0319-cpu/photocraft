const {createCanvas,Image}=require('@napi-rs/canvas'),assert=require('node:assert/strict'),fs=require('node:fs')
const stub=()=>({children:[],append(...args){this.children.push(...args)},replaceChildren(){this.children=[]},click(){this.onclick?.()}})
const el={c:Object.assign(createCanvas(300,200),{clientWidth:300,getBoundingClientRect:()=>({x:0,y:0,width:300,height:200}),setPointerCapture(){}})}
const document={getElementById:id=>el[id]??=stub(),createElement:t=>t==='canvas'?createCanvas(1,1):stub()}
const code=fs.readFileSync(__dirname+'/studio.html','utf8').split('<script>')[1].split('</script>')[0]
eval(code+`
function init(rgb){let a=make(300,200),g=a.getContext('2d');g.fillStyle=rgb;g.fillRect(0,0,300,200);base=a;ink=make(300,200);show(0)}
function pixel(x,y){return [...ctx.getImageData(x,y,1,1).data]}
function line(...pts){for(let [i,[clientX,clientY]] of pts.entries())c[i===0?'onpointerdown':i===pts.length-1?'onpointerup':'onpointermove']({clientX,clientY,isPrimary:true,pointerId:1})}
init('#b45a50');line([30,30],[100,120]);assert.equal(extract().width,70);assert.equal(extract().height,90)
free=true;line([10,10],[110,10],[10,110]);let a=extract();assert.equal(a.getContext('2d').getImageData(90,90,1,1).data[3],0)
assert.equal(a.getContext('2d').getImageData(15,15,1,1).data[3],255)
$('controls').children[1].click();init('#5a8c9b');$('shelf').children[0].click();assert.equal(pixel(115,65)[0],180)
show(3);line([115,65]);line([10,10]);assert.equal(pixel(115,65)[0],117)
show(4);light=25;contrast=10;show(1);const adjusted=pixel(115,65)
line([150,100],[185,120]);$('undo').click()
assert.deepEqual(pixel(115,65),adjusted);assert.equal(light,25);assert.equal(contrast,10);assert(source&&target)
$('redo').click();assert.equal(topper.x,185);$('undo').click()
light=contrast=0;show(3);$('controls').children[0].click();commit();assert.equal(pixel(115,65)[0],117)
show(2);line([20,30],[200,30]);let before=ink.toDataURL();$('undo').click();assert.notEqual(ink.toDataURL(),before);$('redo').click();assert.equal(ink.toDataURL(),before)
show(1);paste(a);line([150,100],[185,120]);assert.equal(pixel(150,85)[0],180);assert.equal(pixel(115,65)[0],117)
$('undo').click();assert.equal(pixel(115,65)[0],180);$('undo').click();assert.equal(pixel(115,65)[0],117)
source=[180,90,80];target=[120,110,90];strength=.5
let mixed=make(3,1),g=mixed.getContext('2d'),raw=g.createImageData(3,1);raw.data.set([180,90,80,255,0,255,0,255,0,0,0,0]);g.putImageData(raw,0,0)
assert.deepEqual([...toned(mixed).getContext('2d').getImageData(0,0,3,1).data],[150,100,85,255,0,255,0,255,0,0,0,0])
reset();contrast=100;render(false);assert(pixel(10,10)[0]<90);contrast=0;light=100;render(false);assert(pixel(10,10)[0]>120);assert(c.toBuffer('image/png').length>100)
console.log('PASS selection, alpha, shelf, composite, tone, surrounding, pencil, undo, redo, brightness, png')
`)
