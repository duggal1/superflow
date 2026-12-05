// Donor material: Shaders Studio src/render/art.ts, see REUSE.md.
const pigment=String.raw`
float paintHash(vec2 p) {
 vec3 q = fract(vec3(p.x,p.y,p.x)*vec3(.1031,.1030,.0973));
 q = q+vec3(dot(q,q.yzx+vec3(33.33)));
 return fract((q.x+q.y)*q.z);
}
// Value and analytic spatial gradient: fixed support-space relief at all resolutions.
vec3 paintNoise(vec2 p) {
 vec2 i = floor(p);
 vec2 f = fract(p);
 vec2 u = f*f*(vec2(3.0)-2.0*f);
 vec2 du = 6.0*f*(vec2(1.0)-f);
 float a = paintHash(i);
 float b = paintHash(i+vec2(1.0,0.0));
 float c = paintHash(i+vec2(0.0,1.0));
 float d = paintHash(i+vec2(1.0,1.0));
 float k = a-b-c+d;
 return vec3(a+(b-a)*u.x+(c-a)*u.y+k*u.x*u.y,du.x*(b-a+k*u.y),du.y*(c-a+k*u.x));
}
float pigmentNoise(vec2 p) {
 return paintNoise(p).x;
}
float pigmentFractal(vec2 p) {
 return .57*pigmentNoise(p)+.28*pigmentNoise(p*2.13+vec2(5.3,8.1))+.15*pigmentNoise(p*4.37+vec2(9.4,2.6));
}
vec2 paintAxes(vec2 p,float angle) {
 return vec2(dot(p,vec2(cos(angle),sin(angle))),dot(p,vec2(-sin(angle),cos(angle))));
}
// A broad irregular brush load ends in sparse contacts with the tooth of the support.
// The actual underlying color shows through; no white grit is painted across the scene.
float paintCoverage(float distance,float pressure,float tooth,float oil,float aa) {
 float dryWidth = mix(.009,.039,oil);
 float body = distance+(pressure-.5)*dryWidth;
 float abrasion = smoothstep(.03,.92,tooth);
 float contact = body-(abrasion-.5)*dryWidth*1.05;
 return smoothstep(-aa,aa,contact);
}
// Finite irregular swaths, not a repeating stamp lattice. The stretched density is
// continuous along the bristles; each swath ends at a different longitudinal position.
float paintSwath(vec2 p,vec2 center,vec2 extent,float angle,float seed,float tooth,float oil,float aa) {
 vec2 q = paintAxes(p-center,angle);
 vec2 v = q/extent;
 float rough = pigmentNoise(q*vec2(7.0,45.0)+vec2(seed,3.1));
 float ends = pigmentNoise(q*vec2(15.0,12.0)+vec2(7.0,seed));
 float taper = 1.0-.48*pow(abs(v.x),2.0);
 float d = min((1.0-abs(v.x))*extent.x,(taper-abs(v.y))*extent.y);
 d = d+(rough-.5)*extent.y*.32+(ends-.5)*extent.y*.20;
 return paintCoverage(d,rough,tooth,oil,aa);
}
vec3 paintLayer(vec3 ground,vec3 pigment,float cover,float load) {
 return mix(ground,pigment,clamp(cover*load,0.0,1.0));
}
vec3 artMaterial(vec2 uv,vec2 res,vec3 dark,vec3 air,vec3 paper,vec3 accent,vec3 under,float phase,float style,float oil,float sketch,vec4 motion) {
 float aspect = res.x/min(res.x,res.y);
 float aa = .8/min(res.x,res.y);
 vec2 p = (uv-vec2(.5))*res/min(res.x,res.y);
 float x = uv.x;
 float y = uv.y;
 float t = modPhase(phase);
 float amount = motion.x;
 float atmosphere = amount*motion.y;
 float driftStrength = amount*motion.z;
 float shimmer = amount*motion.w;
 // Periodic low-frequency displacement of individual pigment passes only.
 float wind = .10*sin(t)+.035*sin(2.0*t+.5)-.035*sin(.5);
 float breath = sin(t+.65)-sin(.65);
 // Grain is a field of compressed fibres and shallow pits, never time dependent.
 vec3 ground = paintNoise(p*vec2(310.0,407.0)+vec2(4.2,9.6));
 vec3 fleck = paintNoise(p*vec2(147.0,213.0)+vec2(8.1,1.4));
 float tooth = clamp(.60*ground.x+.40*fleck.x,0.0,1.0);
 float pressure = pigmentFractal(p*vec2(10.0,23.0)+vec2(7.3,2.0));
 float coarse = pigmentFractal(p*4.9+vec2(2.1,8.4));
 vec3 col = paper;
 float direction = -.13;
 float edge = 0.0;
 // Warm ground, then large opaque passes. Each pass has its own exposed edge.
 col = paintLayer(col,air,paintCoverage(.10,pressure,tooth,oil,aa),1.0);
 if(style<.5){
  // Low, asymmetric woodland and open field. Broad opaque planes, not a gradient landscape.
  float back = .43-.115*exp(-pow(abs(x-.73)*4.7,2.0))-.08*exp(-pow(abs(x-.14)*5.2,2.0))+.11*(pigmentFractal(vec2(x*7.7,2.9))-.5);
  float front = .57-.15*exp(-pow(abs(x-.09)*3.8,2.0))-.067*exp(-pow(abs(x-.95)*5.4,2.0))+.10*(pigmentFractal(vec2(x*10.0,9.1))-.5);
  float field = .64+.07*sin(x*4.2+.8)+.055*(pigmentFractal(vec2(x*8.5,5.4))-.5);
  float sky = 1.0-paintCoverage(y-back,pressure,tooth,oil,aa);
  float lightPass = pigmentFractal(vec2(p.x*3.6-wind*atmosphere*6.0,p.y*11.0+breath*.2*atmosphere));
  float lightMask = smoothstep(.42,.77,lightPass)*sky;
  col = paintLayer(col,mix(air,paper,.40),lightMask,atmosphere*.48);
  float s1 = paintSwath(p+vec2(wind*driftStrength,breath*.008*driftStrength),vec2(-.30*aspect,-.34),vec2(.31*aspect,.027),-.18,2.0,tooth,oil,aa);
  float s2 = paintSwath(p+vec2(-wind*.65*driftStrength,breath*.014*driftStrength),vec2(.27*aspect,-.18),vec2(.22*aspect,.038),-.28,5.0,tooth,oil,aa);
  col = paintLayer(col,mix(accent,paper,.33),max(s1,s2)*sky,.87);
  float far = paintCoverage(y-back,pressure,tooth,oil,aa);
  float near = paintCoverage(y-front,pressure,tooth,oil,aa);
  col = paintLayer(col,mix(dark,under,.56),far,1.0);
  col = paintLayer(col,dark,near,1.0);
  float hillside = paintSwath(p+vec2(wind*.18*atmosphere,0.0),vec2(.29*aspect,.025),vec2(.25*aspect,.064),-.29,11.0,tooth,oil,aa);
  col = paintLayer(col,mix(dark,under,.35),hillside*near,.89);
  float meadow = paintCoverage(y-field,pressure,tooth,oil,aa);
  col = paintLayer(col,paper,meadow,1.0);
  float ochre = paintSwath(p,vec2(-.18*aspect,.23),vec2(.60*aspect,.071),-.035,13.0,tooth,oil,aa);
  float green = paintSwath(p+vec2(wind*.30*shimmer,breath*.015*shimmer),vec2(.17*aspect,.16),vec2(.42*aspect,.047),.06,16.0,tooth,oil,aa);
  float foreground = paintSwath(p,vec2(-.28*aspect,.45),vec2(.31*aspect,.033),.04,19.0,tooth,oil,aa);
  col = paintLayer(col,accent,ochre*meadow,.98);
  col = paintLayer(col,under,green*meadow,1.0);
  col = paintLayer(col,mix(accent,paper,.48),foreground*meadow,.85);
  float fieldEdge = 1.0-smoothstep(.002,.032,abs(y-field));
  edge = max(fieldEdge,1.0-smoothstep(.002,.035,abs(y-front)));
  direction = mix(-.13,.23,near*(1.0-meadow));
 }else if(style<1.5){
  // An original sky study: long dry scumbles surrounding a bank of broken opaque cloud.
  float drift = wind*driftStrength;
  float cloudBreath = breath*.027*driftStrength;
  vec2 cloudP = p+vec2(drift,0.0);
  col = paintLayer(col,mix(air,dark,.38),paintSwath(p,vec2(.09*aspect,-.35),vec2(.75*aspect,.16),-.045,3.0,tooth,oil,aa),.84);
  float bankA = .135-length(vec2((x-.25+drift)*.56,(y-.40+cloudBreath)*1.15));
  float bankB = .155-length(vec2((x-.43+drift)*.62,(y-.32-cloudBreath*.7)*1.04));
  float bankC = .11-length(vec2((x-.60+drift)*.57,(y-.40+cloudBreath*.5)*1.18));
  float bank = max(max(bankA,bankB),bankC)+.10*(coarse-.5);
  float glaze = pigmentFractal(vec2(p.x*4.0-wind*atmosphere*5.0,p.y*10.0));
  col = paintLayer(col,mix(air,paper,.35),smoothstep(.42,.76,glaze),atmosphere*.45);
  float cloudA = paintCoverage(bank,pressure,tooth,oil,aa);
  float cloudB = paintCoverage(bank-.024+.055*(.48-y)+.065*(pressure-.5),pressure,tooth,oil,aa);
  float cloudC = paintSwath(cloudP,vec2(.34*aspect,.23),vec2(.33*aspect,.057),-.10,15.0,tooth,oil,aa);
  col = paintLayer(col,mix(air,dark,.26),max(cloudA,cloudB),.95);
  col = paintLayer(col,mix(paper,accent,.13),max(cloudB,cloudC),1.0);
  float upper = paintCoverage(bank-.055+.20*(.40-y),pressure,tooth,oil,aa)*cloudA;
  col = paintLayer(col,paper,upper,1.0);
  float light = paintSwath(cloudP,vec2(.01*aspect,-.16),vec2(.22*aspect,.035),-.16,23.0,tooth,oil,aa)*cloudA;
  col = paintLayer(col,paper,light,1.0);
  float low = paintSwath(cloudP,vec2(-.12*aspect,.32),vec2(.44*aspect,.042),.02,26.0,tooth,oil,aa);
  col = paintLayer(col,mix(under,air,.52),low,.8);
  edge = max(max(cloudA*(1.0-upper),cloudC),low)*.5;
  direction = -.19;
 }else{
  // Coast: blue horizon, dark headland and a pale sweep of sand with broken wave marks.
  float shore = .63+.28*(x-.5)+.065*sin(x*4.4)+.055*(coarse-.5);
  float headland = min(.31-x+.07*(coarse-.5),y-.30-.23*x);
  float sea = paintCoverage(y-.36,pressure,tooth,oil,aa);
  col = paintLayer(col,mix(dark,air,.64),sea,1.0);
  float water = paintSwath(p+vec2(wind*.7*shimmer,breath*.035*shimmer),vec2(.18*aspect,.075),vec2(.52*aspect,.082),-.06,3.0,tooth,oil,aa);
  col = paintLayer(col,air,water*sea,.90);
  float cliff = paintCoverage(headland,pressure,tooth,oil,aa);
  col = paintLayer(col,dark,cliff,1.0);
  float ledge = paintSwath(p,vec2(-.35*aspect,.015),vec2(.22*aspect,.051),.21,6.0,tooth,oil,aa);
  col = paintLayer(col,under,ledge*cliff,.96);
  float sand = paintCoverage(y-shore,pressure,tooth,oil,aa);
  col = paintLayer(col,mix(paper,accent,.36),sand,1.0);
  float sunlit = paintSwath(p,vec2(.12*aspect,.32),vec2(.51*aspect,.11),.22,12.0,tooth,oil,aa);
  col = paintLayer(col,paper,sunlit*sand,1.0);
  float foam = paintCoverage(.022-abs(y-shore+.026+.025*shimmer*sin(x*12.0+t)),pressure,tooth,oil,aa);
  col = paintLayer(col,paper,foam*(1.0-cliff),.96);
  float streak = paintSwath(p+vec2(-wind*shimmer,breath*.027*shimmer),vec2(.22*aspect,-.015),vec2(.31*aspect,.015),-.04,19.0,tooth,oil,aa);
  col = paintLayer(col,mix(paper,air,.49),streak*sea*(1.0-cliff)*(1.0-sand),.88);
  float wave = pigmentNoise(vec2(p.x*8.0-wind*shimmer*8.0,p.y*65.0+breath*shimmer));
  float waterMask = sea*(1.0-cliff)*(1.0-sand);
  col = paintLayer(col,mix(air,paper,.58),smoothstep(.62,.86,wave)*waterMask,shimmer*.46);
  edge = 1.0-smoothstep(.002,.036,abs(y-shore));
  direction = mix(-.05,.24,sand);
 }
 // Scumbling: broad broken deposits at two directions, with local color only.
 // The relief is the differential of pigment thickness, not a moving light or embossed grid.
 vec2 q = paintAxes(p,direction);
 vec2 r = paintAxes(p,direction+1.04);
 vec3 knife = paintNoise(q*vec2(12.0,96.0)+vec2(5.7,1.1));
 vec3 bristle = paintNoise(r*vec2(35.0,210.0)+vec2(6.4,4.1));
 float scrape = pigmentFractal(q*vec2(6.0,31.0)+vec2(13.1,6.9));
 float contact = smoothstep(.47,.71,scrape+(tooth-.5)*.23);
 float skipped = smoothstep(.53,.83,tooth)*contact;
 col = paintLayer(col,mix(col,paper,.40),skipped,oil*(.31+.44*edge));
 float tint = smoothstep(.50,.77,pressure)*contact;
 col = paintLayer(col,mix(col,accent,.31),tint,oil*.62);
 // Grazing diffuse shading: sharp, shallow ridges and compressed fibre depressions.
 float thickness = smoothstep(.24,.77,pressure);
 float ridgeMask = smoothstep(.30,.73,scrape);
 float relief = .060*(knife.y-.8*knife.z)*ridgeMask*thickness+.033*(bristle.y-.6*bristle.z)*(1.0-ridgeMask)*thickness+.019*(ground.y-ground.z)*(1.0-.58*thickness)+.014*(fleck.y-fleck.z);
 col = clamp(col*(1.0+relief*(.40+.92*oil)),vec3(0.0),vec3(1.0));
 float incise = smoothstep(.66,.85,bristle.x)*smoothstep(.55,.79,scrape)*(1.0-contact);
 col = paintLayer(col,dark,incise,sketch*.30);
 // Stable support and brush relief: no global UV warp or time-dependent grain.
 return clamp(col,vec3(0.0),vec3(1.0));
}
`;
const vertex='#version 300 es\nin vec2 a;void main(){gl_Position=vec4(a,0.,1.);}';
const reference=String.raw`
float refHash(vec2 p){
 vec3 q=fract(vec3(p.x,p.y,p.x)*vec3(.1031,.1030,.0973));
 q=q+vec3(dot(q,q.yzx+vec3(33.33)));
 return fract((q.x+q.y)*q.z);
}
float refNoise(vec2 p){
 vec2 i=floor(p);vec2 f=fract(p);vec2 w=f*f*(vec2(3.0)-2.0*f);
 return mix(mix(refHash(i),refHash(i+vec2(1,0)),w.x),mix(refHash(i+vec2(0,1)),refHash(i+vec2(1,1)),w.x),w.y);
}
float refFbm(vec2 p){
 return .55*refNoise(p)+.28*refNoise(p*2.07+vec2(13,7))+.12*refNoise(p*4.21+vec2(2,19))+.05*refNoise(p*8.41+vec2(31,3));
}
float refEllipse(vec2 p,vec2 c,vec2 r){return 1.0-length((p-c)/r);}
float refSegment(vec2 p,vec2 a,vec2 b,float ra,float rb){
 vec2 v=b-a;float t=clamp(dot(p-a,v)/dot(v,v),0.0,1.0);
 return mix(ra,rb,t)-length(p-a-v*t);
}
vec3 refGrade(vec3 c,float saturation){
 float l=dot(c,vec3(.2126,.7152,.0722));
 return clamp(mix(vec3(l),c,saturation*2.0),vec3(0),vec3(1));
}


vec3 lakePigment(vec2 uv,vec2 res,vec3 dark,vec3 air,vec3 paper,vec3 accent,vec3 under,float phase,float oil,float sketch,vec4 motion){
 float x=uv.x;float y=uv.y;float aa=max(.001,1.0/min(res.x,res.y));
 float t=phase-floor(phase/6.28318530718)*6.28318530718;
 vec2 p=uv*vec2(1.78,1.0);
 float n=refFbm(p*vec2(8,13));float coarse=refFbm(p*5.0);
 float bristle=refNoise(p*vec2(95,380)+vec2(3,8));
 float scumble=refNoise(p*vec2(38,145)+vec2(8,4));
 float tooth=refNoise(p*vec2(350,460));
 float edge=(n-.5)*.016;
 vec3 sky=mix(air,mix(air,paper,.55),smoothstep(.05,.61,y));
 sky=mix(sky,mix(air,paper,.14),.17*coarse);
 float drift=.021*motion.x*motion.z*sin(t);
 vec2 cp=uv+vec2(drift,0);
 float cloud=max(max(refEllipse(cp,vec2(.21,.15),vec2(.19,.125)),refEllipse(cp,vec2(.30,.075),vec2(.105,.085))),refEllipse(cp,vec2(.12,.20),vec2(.16,.068)));
 cloud=max(cloud,max(refEllipse(cp,vec2(.41,.37),vec2(.14,.105)),refEllipse(cp,vec2(.35,.28),vec2(.078,.09))));
 cloud=max(cloud,max(refEllipse(cp,vec2(.91,.065),vec2(.21,.14)),refEllipse(cp,vec2(.62,.47),vec2(.12,.043))));
 float cloudField=cloud+(refFbm((cp+vec2(.012*sin(t)*motion.x*motion.y,0))*vec2(24,33))-.5)*1.35;
 float cloudMask=smoothstep(-.12,.15,cloudField)*(1.0-smoothstep(.49,.59,y));
 vec3 cloudShadow=mix(air,paper,.50);
 vec3 cloudLight=mix(paper,accent,.13);
 float cloudLit=smoothstep(.04,.52,cloudField+(scumble-.5)*.34);
 vec3 c=mix(sky,mix(cloudShadow,cloudLight,cloudLit),cloudMask);
 // Mountain silhouettes: successive ridges have less chromatic and tonal contrast at distance.
 float far=.57-.056*exp(-pow(abs(x-.43)*8.5,2.0))-.026*exp(-pow(abs(x-.13)*11.0,2.0))+.030*(refFbm(vec2(x*14.0,4.2))-.5);
 float mid=.615-.039*exp(-pow(abs(x-.15)*6.5,2.0))-.055*exp(-pow(abs(x-.76)*7.3,2.0))+.054*(refFbm(vec2(x*12.0,8.4))-.5);
 float near=.675+.040*sin(x*9.0+.2)+.055*(refFbm(vec2(x*17.0,13.1))-.5);
 vec3 farCol=mix(air,dark,.37);vec3 midCol=mix(air,dark,.59);vec3 nearCol=mix(mix(dark,under,.24),air,.28);
 c=mix(c,farCol,smoothstep(-aa,aa,y-far+edge*.26));
 c=mix(c,midCol,smoothstep(-aa,aa,y-mid+edge*.42));
 c=mix(c,nearCol*(.85+.32*n),smoothstep(-aa,aa,y-near+edge*.6));
 // The lake is a shallow irregular basin, occluded by nearer rolling land.
 float lakeTop=.723+.018*sin(x*9.0+1.1)+.015*(refNoise(vec2(x*27.0,2.3))-.5);
 float lakeBottom=.865-.115*pow(abs(x-.48)*1.8,1.5)+.012*(refFbm(vec2(x*21.0,9.3))-.5);
 float lakeMask=smoothstep(-aa,aa,y-lakeTop)*smoothstep(-aa,aa,lakeBottom-y)*smoothstep(.12,.23,x)*(1.0-smoothstep(.73,.89,x));
 float ripple=refNoise(vec2(x*31.0,y*360.0+.6*sin(t)*motion.x*motion.w));
 float reflected=exp(-pow(abs(x-.47)*8.5,2.0))*(.3+.7*ripple);
 vec3 water=mix(mix(air,dark,.24),mix(air,paper,.65),smoothstep(.1,.9,ripple)*.55);
 water=mix(water,mix(paper,accent,.18),reflected*.42);
 c=mix(c,water,lakeMask);
 float land=.84-.22*pow(max(x,0.0),2.2)-.11*exp(-pow(x*5.1,2.0))+.025*sin(8.8*x)+.042*(refFbm(vec2(x*12.0,21.0))-.5);
 float grass=smoothstep(-aa,aa,y-land+edge);
 float patches=refFbm(p*vec2(12,21)+vec2(7,3));
 vec3 grassShadow=mix(dark,under,.40);
 vec3 grassSun=mix(under,accent,.38);
 float sun=smoothstep(.29,.74,patches+.18*x+.08*(y-.8));
 vec3 meadow=mix(grassShadow,grassSun,sun);
 meadow=mix(meadow,mix(accent,paper,.27),smoothstep(.65,.91,patches+.22*scumble)*.37);
 c=mix(c,meadow,grass);
 // Broken, directional marks in the foreground, not uniform noise over the sky.
 float blades=refNoise(p*vec2(160,72)+vec2(3,7));
 float flecks=smoothstep(.86,.98,blades)*smoothstep(.48,.78,scumble)*grass;
 c=mix(c,mix(paper,accent,.36),flecks*.73);
 // Rocks are irregular mineral planes, partly buried by meadow.
 float rock=max(refEllipse(uv,vec2(.055,.82),vec2(.093,.076)),refEllipse(uv,vec2(.17,.91),vec2(.073,.045)));
 rock=max(rock,max(refEllipse(uv,vec2(.68,.95),vec2(.09,.056)),refEllipse(uv,vec2(.61,.79),vec2(.04,.024))));
 float rockMask=smoothstep(-.04,.04,rock+(coarse-.5)*.36);
 vec3 stone=mix(mix(dark,paper,.46),mix(paper,accent,.14),smoothstep(.35,.72,n+(bristle-.5)*.26));
 c=mix(c,stone,rockMask*grass);
 // Oak silhouette: tapered connected limbs, then irregular overlapping foliage masses.
 // Local coordinates preserve the tree's aspect instead of stretching it with the canvas.
 vec2 q=vec2((x-.82)*clamp(res.x/res.y,1.0,2.3),y);
 float trunk=refSegment(q,vec2(.075,.685),vec2(.035,.49),.046,.024);
 trunk=max(trunk,refSegment(q,vec2(.035,.49),vec2(-.038,.36),.024,.017));
 trunk=max(trunk,refSegment(q,vec2(-.038,.36),vec2(-.18,.30),.017,.007));
 trunk=max(trunk,refSegment(q,vec2(-.18,.30),vec2(-.37,.32),.007,.003));
 trunk=max(trunk,refSegment(q,vec2(-.038,.36),vec2(.032,.23),.015,.008));
 trunk=max(trunk,refSegment(q,vec2(.032,.23),vec2(.19,.17),.008,.003));
 trunk=max(trunk,refSegment(q,vec2(.035,.49),vec2(-.13,.43),.014,.006));
 trunk=max(trunk,refSegment(q,vec2(-.13,.43),vec2(-.29,.46),.006,.002));
 trunk=max(trunk,refSegment(q,vec2(.032,.23),vec2(-.09,.14),.009,.003));
 float bark=refNoise(q*vec2(145,29)+vec2(6,4));
 vec3 wood=mix(dark,mix(dark,accent,.42),smoothstep(.25,.78,bark));
 c=mix(c,wood,smoothstep(-aa,aa,trunk+(n-.5)*.009));
 float crown=max(refEllipse(q,vec2(-.25,.26),vec2(.205,.105)),refEllipse(q,vec2(-.13,.18),vec2(.17,.115)));
 crown=max(crown,max(refEllipse(q,vec2(.055,.15),vec2(.17,.104)),refEllipse(q,vec2(.19,.23),vec2(.18,.10))));
 crown=max(crown,max(refEllipse(q,vec2(-.18,.39),vec2(.18,.086)),refEllipse(q,vec2(.045,.31),vec2(.18,.105))));
 crown=max(crown,refEllipse(q,vec2(.26,.38),vec2(.14,.10)));
 float leaf=refFbm(q*vec2(29,43)+vec2(8,11));float clusters=refNoise(q*vec2(82,110));
 float canopy=smoothstep(-.035,.045,crown+(leaf-.5)*1.13+(clusters-.5)*.22);
 float leafLight=smoothstep(.46,.78,leaf+.12*(.35-y)+.13*clusters);
 vec3 foliage=mix(dark,mix(under,accent,.28),leafLight*.79);
 foliage=mix(foliage,mix(under,paper,.22),smoothstep(.77,.93,clusters)*leafLight*.45);
 c=mix(c,foliage,canopy);
 // Static shallow impasto: directional bristle relief and sparse dry-contact gaps.
 float relief=(bristle-.5)*.18+(scumble-.5)*.12+(tooth-.5)*.035;
 c=c*(1.0+oil*relief);
 c=mix(c,mix(c,paper,.25),oil*smoothstep(.72,.94,scumble)*.26);
 c=mix(c,mix(c,dark,.28),sketch*smoothstep(.82,.96,bristle)*.32);
 return clamp(c,vec3(0),vec3(1));
}
vec3 lakeMaterial(vec2 uv,vec2 res,vec3 dark,vec3 air,vec3 paper,vec3 accent,vec3 under,float phase,float oil,float sketch,vec4 motion,vec2 grade){
 vec3 c=lakePigment(uv,res,dark,air,paper,accent,under,phase,oil,sketch,motion);
 // A genuine spatial filter, zero additional evaluations at the default sharp setting.
 if(grade.y>.001){
  vec2 d=vec2(res.y/res.x,1.0)*(.001+.016*grade.y)*grade.y;
  c=c*.36+lakePigment(clamp(uv+vec2(d.x,0),vec2(0),vec2(1)),res,dark,air,paper,accent,under,phase,oil,sketch,motion)*.16
  +lakePigment(clamp(uv-vec2(d.x,0),vec2(0),vec2(1)),res,dark,air,paper,accent,under,phase,oil,sketch,motion)*.16
  +lakePigment(clamp(uv+vec2(0,d.y),vec2(0),vec2(1)),res,dark,air,paper,accent,under,phase,oil,sketch,motion)*.16
  +lakePigment(clamp(uv-vec2(0,d.y),vec2(0),vec2(1)),res,dark,air,paper,accent,under,phase,oil,sketch,motion)*.16;
 }
 return refGrade(c,grade.x);
}


vec3 aetherMaterial(vec2 uv,vec2 res,vec3 dark,vec3 mid,vec3 light,vec4 controls,float phase,float grain,float contrast,float noiseAmount){
 float t=phase-floor(phase/6.28318530718)*6.28318530718;
 float flow=controls.w;
 // A closed orbit, not texture scrolling. Each lobe follows a different, bounded path.
 vec2 motion=vec2(.055*sin(t),.029*(cos(t)-1.0))*flow;
 vec2 q=uv+vec2(0,(controls.x-.5)*.46);
 vec2 warp=vec2(refFbm(q*vec2(3.4,4.2)+vec2(2.1,7.3)),refFbm(q*vec2(4.2,3.1)+vec2(8.1,2.7)))-vec2(.5);
 q=q+warp*(.08+.24*flow);
 float left=refEllipse(q+motion,vec2(-.08,.38),vec2(.41,.32));
 float right=refEllipse(q-motion*.72,vec2(.77,.49),vec2(.37,.37));
 float bottom=refEllipse(q+vec2(-motion.y,motion.x)*.6,vec2(.51,.94),vec2(.62,.40));
 float core=max(max(left,right),bottom);
 float pearl=refFbm(q*vec2(9.0,11.0)+vec2(2.6,13.1));
 float field=core+(pearl-.5)*(.29+.28*flow);
 float soft=mix(.09,.39,controls.y);
 float coverage=smoothstep(-soft,soft*.72,field);
 // The dark channels remain saturated; whitening occurs in distinct luminous masses.
 vec3 vivid=refGrade(mid,.77);
 vec3 base=mix(dark,vivid,.74+.20*refNoise(q*vec2(5,6)));
 vec3 mist=mix(vivid,light,.58);
 vec3 white=mix(light,vec3(1),.46);
 vec3 c=mix(base,mist,smoothstep(-soft*1.7,soft*.18,field));
 c=mix(c,white,coverage);
 // Fine static grain is strongest at the transition; no time-varying random seed.
 vec2 pixel=floor(uv*res);
 float g=refHash(pixel)-.5;
 float g2=refHash(pixel+vec2(17,43))-.5;
 float rim=1.0-smoothstep(.04,.60,abs(field));
 float structure=refNoise(q*vec2(42,55));
 c=c+vec3((g+g2*.55)*grain*(.045+.24*rim)*(1.0-.62*coverage));
 c=mix(c,vivid,smoothstep(.62,.94,structure)*noiseAmount*rim*.22);
 // Very thin diagonal specular traces, with asymmetric width and localized envelopes.
 float lineY=.30-.17*uv.x+.012*sin(t+.7)*flow;
 float dist=abs(uv.y-lineY);
 float beam=exp(-dist/max(.0017,1.1/res.y))*smoothstep(.41,.80,uv.x);
 float bloom=exp(-dist/.016)*smoothstep(.49,.90,uv.x)*.22;
 float low=exp(-abs(uv.y-(1.13-.18*uv.x+.009*sin(t+2.0)*flow))/.003)*smoothstep(.67,.98,uv.x)*.42;
 c=c+mix(light,vec3(1),.60)*(beam+bloom+low)*controls.z*.55;
 // Sparse, low-contrast halftone only at the lateral edges of the optical field.
 vec2 cell=fract(pixel/max(4.0,min(res.x,res.y)/115.0))-vec2(.5);
 float dotMask=1.0-smoothstep(.10,.24,length(cell));
 float edgeMask=max(smoothstep(.74,.99,uv.x),1.0-smoothstep(.12,.30,uv.x));
 c=mix(c,white,dotMask*edgeMask*rim*noiseAmount*.20);
 c=mix(vec3(.5),c,mix(.78,1.22,contrast));
 return clamp(c,vec3(0),vec3(1));
}
`;
const fragment=`#version 300 es
precision highp float;
uniform vec2 resolution;
uniform float scene;
out vec4 color;
float modPhase(float t){return mod(t,6.28318530718);}
${pigment}
${reference}
// A second material pass: broad distant light and a dark shoreline, no UI gradients.
void main(){
 vec2 uv=vec2(gl_FragCoord.x,resolution.y-gl_FragCoord.y)/resolution;
 vec3 dark=vec3(.035,.065,.095), air=mix(vec3(.26,.37,.46),vec3(.33,.42,.50),scene*.3), paper=vec3(.74,.73,.64), accent=vec3(.37,.53,.58), under=vec3(.09,.18,.21);
 vec4 motion=vec4(.25,.3,.15,.2);
 vec3 lake=lakePigment(uv,resolution,dark,air,paper,accent,under,.5+scene*.8,.83,.16,motion);
 vec3 pigmentColor=artMaterial(uv,resolution,dark,air,paper,accent,under,.5,scene,1.,.24,motion);
 vec3 atmosphere=aetherMaterial(uv,resolution,dark,air,paper,vec4(.55,.37,.28,.15),.2+scene,.18,.23,.16);
 float sky=1.-smoothstep(.32,.53,uv.y);
 vec3 painted=mix(lake,pigmentColor,.09);
 painted=mix(painted,atmosphere,sky*.13);
 color=vec4(clamp(painted,0.,1.),1.);
}`;
export function mountArt(canvas){
 const gl=canvas.getContext('webgl2',{alpha:false,antialias:false,preserveDrawingBuffer:true});let scene=0,program,observer;
 function staticArt(){canvas.hidden=true;canvas.parentElement.style.background='#182332';canvas.parentElement.setAttribute('aria-label','Artwork unavailable');canvas.parentElement.dataset.artUnavailable='true';}
 if(!gl){staticArt();return {setScene(){},destroy(){}}}
 function shader(type,source){const s=gl.createShader(type);gl.shaderSource(s,source);gl.compileShader(s);if(!gl.getShaderParameter(s,gl.COMPILE_STATUS))throw Error(gl.getShaderInfoLog(s));return s}
 try{
  program=gl.createProgram();gl.attachShader(program,shader(gl.VERTEX_SHADER,vertex));gl.attachShader(program,shader(gl.FRAGMENT_SHADER,fragment));gl.linkProgram(program);if(!gl.getProgramParameter(program,gl.LINK_STATUS))throw Error(gl.getProgramInfoLog(program));gl.useProgram(program);
  const buffer=gl.createBuffer();gl.bindBuffer(gl.ARRAY_BUFFER,buffer);gl.bufferData(gl.ARRAY_BUFFER,new Float32Array([-1,-1,3,-1,-1,3]),gl.STATIC_DRAW);const loc=gl.getAttribLocation(program,'a');gl.enableVertexAttribArray(loc);gl.vertexAttribPointer(loc,2,gl.FLOAT,false,0,0);
  const size=gl.getUniformLocation(program,'resolution'),style=gl.getUniformLocation(program,'scene');
  function draw(){const dpr=Math.min(devicePixelRatio||1,1.5);canvas.width=Math.max(1,Math.min(1200,Math.round(canvas.clientWidth*dpr)));canvas.height=Math.max(1,Math.min(1400,Math.round(canvas.clientHeight*dpr)));gl.viewport(0,0,canvas.width,canvas.height);gl.uniform2f(size,canvas.width,canvas.height);gl.uniform1f(style,scene);gl.drawArrays(gl.TRIANGLES,0,3)}
  observer=new ResizeObserver(draw);observer.observe(canvas);draw();canvas.addEventListener('webglcontextlost',event=>{event.preventDefault();observer.disconnect();staticArt()},{once:true});return {setScene(value){scene=value;draw()},destroy(){observer.disconnect();gl.deleteProgram(program);gl.deleteBuffer(buffer)}};
 }catch(error){console.error('Artwork shader:',error);observer?.disconnect();staticArt();return {setScene(){},destroy(){}}}
}
