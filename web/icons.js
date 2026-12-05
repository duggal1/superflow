// Custom glyphs on a 9x9 grid of two-unit cells.
const glyphs={
 Dashboard:['000100000','001110000','011111000','111111100','011001100','011001100','011001100','011111100','000000000'],
 History:['001111100','011000110','110010011','100010001','100011101','100000001','110000011','011000110','001111100'],
 Settings:['010000010','111111111','010000010','000000000','001111100','001000100','111111111','001000100','000000000'],
 microphone:['000111000','001111100','001111100','101111101','101111101','100000001','011111110','000010000','001111100'],
 accessibility:['000111000','000111000','111111111','000111000','000111000','001101100','001000100','011000110','110000011'],
 inputMonitoring:['111111111','100000001','101010101','100000001','101010101','100000001','101111101','100000001','111111111'],
 play:['010000000','011000000','011100000','011110000','011111000','011110000','011100000','011000000','010000000'],
 stop:['000000000','011111110','011111110','011111110','011111110','011111110','011111110','011111110','000000000'],
 mark:['000010000','000010000','001010100','001010100','101010101','101010101','001010100','001010100','000010000']
};
export function pixelIcon(name){
 const rows=glyphs[name];if(!rows)throw Error('Unknown glyph '+name);
 const ns='http://www.w3.org/2000/svg',svg=document.createElementNS(ns,'svg');svg.setAttribute('viewBox','0 0 18 18');svg.setAttribute('width','18');svg.setAttribute('height','18');svg.setAttribute('aria-hidden','true');svg.setAttribute('shape-rendering','crispEdges');svg.classList.add('pixel-icon');
 const path=document.createElementNS(ns,'path');let d='';for(let y=0;y<9;y++)for(let x=0;x<9;x++)if(rows[y][x]==='1')d+='M'+(x*2)+' '+(y*2)+'h2v2h-2z';path.setAttribute('d',d);path.setAttribute('fill','currentColor');svg.append(path);return svg;
}
