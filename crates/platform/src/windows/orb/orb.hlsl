// Copyright (C) 2026 Christian Buzzetti
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

// BuzzAgent's orb (`voz-orbe.js`) and the backgrounds behind it (`estudio.css`), as Direct3D
// draws them. The names are the ones they have there.

cbuffer Orbe : register(b0) {
  float tiempo, voz, claro, estilo;
  float3 superficie; float modoCursor;
  float3 acento; float libre0;
  float3 reflejoTema; float libre1;
  float4 cursor;
  float4 tonoCuerpo;
  float2 mirada; float2 libre2;
  row_major float3x3 orientacion;
  float4 fondo;   // which, width, height, pixels a unit
  float4 fuerza;  // of the main color, the reflex and the threads; clear in the middle
};

struct Punto { float4 lugar : SV_Position; float2 uv : TEXCOORD0; };

// One triangle over the whole picture.
Punto lienzo(uint n : SV_VertexID) {
  Punto q;
  q.uv = float2(n == 2 ? 3. : -1., n == 1 ? 3. : -1.);
  q.lugar = float4(q.uv, 0., 1.);
  return q;
}

float hash21(float2 p) {
  p = frac(p * float2(127.1, 311.7));
  p += dot(p, p + 34.53);
  return frac(p.x * p.y);
}

float ruido(float2 p) {
  float2 i = floor(p);
  float2 f = frac(p);
  float2 u = f * f * (3.0 - 2.0 * f);
  return lerp(
    lerp(hash21(i), hash21(i + float2(1.0, 0.0)), u.x),
    lerp(hash21(i + float2(0.0, 1.0)), hash21(i + float2(1.0, 1.0)), u.x),
    u.y
  );
}

float fbm(float2 p) {
  float v = 0.0;
  float a = 0.5;
  float2x2 rot = float2x2(0.80, -0.60, 0.60, 0.80);
  for (int i = 0; i < 4; i++) {
    v += a * ruido(p);
    p = mul(p, rot) * 2.03 + float2(1.7, 9.2);
    a *= 0.5;
  }
  return v;
}

float2x2 rot2(float a) {
  float c = cos(a), s = sin(a);
  return float2x2(c, -s, s, c);
}
float2 girar(float a, float2 v) { return mul(v, rot2(a)); }

float3 local(float3 n) { return mul(n, orientacion); }

float3 plano(float inc,float giro) {
  return mul(orientacion, float3(sin(giro)*sin(inc),-cos(giro)*sin(inc),cos(inc)));
}
float2 tangentePlano(float3 eje) {
  return length(eje.xy)>.0001 ? normalize(float2(-eje.y,eje.x)) : float2(1.,0.);
}
float2 proyectar(float2 p, float3 eje) {
  float2 u=tangentePlano(eje);
  return float2(dot(p,u),dot(p,float2(-u.y,u.x)));
}
float3 anilloOrbital(float2 p, float radioOrbita, float inclinacion, float giroPlano, float fasePulso, float grosor) {
  float3 eje=plano(inclinacion,giroPlano);
  float2 q=proyectar(p,eje);
  float alto=max(.018,abs(eje.z));
  float2 elipse=float2(q.x,q.y/alto);
  float dRad=length(elipse);
  float dist=abs(dRad-radioOrbita)*alto/max(.17,length(normalize(elipse+.00001)*float2(alto,1.)));
  dist=max(dist,abs(q.x)-radioOrbita);
  float zAnillo=elipse.y*length(eje.xy)*(eje.z<0. ? -1. : 1.);
  float3 punto=local(float3(p,zAnillo));
  punto.xy=girar(giroPlano, punto.xy);
  float ang=atan2(punto.y*cos(inclinacion)+punto.z*sin(inclinacion),punto.x+.00001);
  float linea = exp(-dist * dist / (grosor * grosor));
  float halo = exp(-dist / (grosor * 4.8)) * 0.24;

  float ondaA = pow(max(0.0, 0.5 + 0.5 * cos(ang - fasePulso)), 14.0);
  float ondaB = pow(max(0.0, 0.5 + 0.5 * cos(ang + fasePulso * 0.72 + 2.1)), 18.0);
  float paquete = (ondaA + 0.72 * ondaB) * exp(-dist / (grosor * 2.5));

  float total = linea * (0.44 + 0.56 * (0.5 + 0.5 * sin(ang * 3.0 - fasePulso * 0.5))) + halo;
  float frente = smoothstep(-0.08, 0.14, zAnillo);
  return float3(total * frente, total * (1.0 - frente), paquete * max(frente,smoothstep(.96,1.02,length(p))));
}

float campoCaustico(float2 vidrio, float t, float energiaVoz, float influencia, float4 cur) {
  float2 q = vidrio;
  float2 warp = float2(
    fbm(q * 2.05 + float2(t * 0.22, -t * 0.16)),
    fbm(q * 2.05 + float2(-t * 0.18, t * 0.24) + 4.2)
  );
  q += (warp - 0.5) * (0.60 + 0.14 * energiaVoz);
  float curva = q.x * 0.92 + q.y * 0.54
    + 0.32 * sin(q.y * 4.3 + t * 1.45)
    + 0.21 * cos(q.x * 3.7 - t * 1.12)
    + energiaVoz * 0.14 * sin(q.y * 8.5 - t * 4.2);
  curva = lerp(curva, (vidrio.y - cur.y) * 1.15 + 0.18 * sin(vidrio.x * 8.5 + cur.w), influencia * 0.80);
  return curva;
}

float perfil(float x) { return 1. / (1. + x*x); }

float2 explorar(inout float2 p, float2 q, float fuerza) {
  float d=length(q);
  float a=atan2(q.y,q.x+.00001);
  float2 luz=((float2)(0.));
  if (modoCursor==1.) {

    float t=tiempo*2.6;
    float angulo=.55*sin(t*.37);
    float2 v=girar(angulo, q);
    float2 fase=8.*v+1.6*sin(5.*v.yx+float2(t,-t*.73))+float2(-t,t*.86);
    float2 pendiente=sin(fase);
    float campo=exp(-3.6*d*d);
    p+=girar(-angulo, (.115*campo*pendiente));
    float2 compresion=1.-cos(fase);
    float foco=pow(.25*compresion.x*compresion.y,2.);
    luz=campo*float2(.21*dot(compresion,compresion),.96*foco);
  } else if (modoCursor==2.) {
    
    float campo=exp(-4.1*d*d);
    float oleaje=18.*d-4.6*tiempo+.75*sin(3.*a+tiempo)*smoothstep(0.,.3,d);
    float onda=sin(oleaje);
    p-=q*campo*(.45+.08*sin(tiempo*2.)+.12*onda);
    float cresta=pow(.5+.5*cos(oleaje),6.);
    float refraccion=campo*smoothstep(.04,.26,d);
    float foco=.5+.5*sin(2.*a+tiempo*2.+.7*onda);
    luz=refraccion*float2(.44+.36*onda,cresta*(.15+.82*foco));
  } else if (modoCursor==3.) {
    
    for(int i=0;i<5;i++){
      float k=float(i);
      float ang=1.256637*k+.24*tiempo+.22*sin(k*4.+tiempo);
      float2 eje=float2(cos(ang),sin(ang))-cursor.xy;
      float u=clamp(dot(q,eje)/max(.001,dot(eje,eje)),0.,1.);
      float arco=sin(3.14159*u);
      float2 delta=q-u*eje+float2(eje.y,-eje.x)*arco*
        (.12*sin(k+tiempo*2.+u*6.)+.023*sin(u*24.-tiempo*6.+k));
      float r=length(delta);
      float corriente=.5+.5*cos(9.*u-5.*tiempo+k);
      luz+=float2(.28*perfil(r*21.),(.22+.64*corriente)*perfil(r*100.));
    }
  } else {
    
    float giro=exp(-5.*d*d);
    p=cursor.xy+girar(1.12*giro, q);
    float radio=log(.12+d);
    float fase=a+3.2*radio-tiempo*2.3+.24*sin(8.*d+tiempo);
    float2 flujo=float2(cos(fase),sin(fase));
    float nube=ruido(flujo*3.2+float2(radio*3.+tiempo,tiempo*.45));
    float veta=.5+.5*cos(3.*fase+3.6*nube);
    float polvo=ruido(13.*flujo+float2(17.*radio+tiempo*7.,tiempo));
    float masa=exp(-3.9*d*d)*smoothstep(.01,.12,d);
    float cinta=masa*pow(veta,3.)*(.35+.9*nube);
    luz=float2(.64*cinta+.14*giro,cinta*(.13+1.85*pow(polvo,4.)));
  }
  return fuerza*luz;
}

float3 esferaInterior(float2 v) {
  float r2=dot(v,v);
  return float3(2.*v,1.-r2)/(1.+r2);
}
float motas(float3 direccion, float escala, float t, float semilla) {
  float divisor=1.+direccion.z;
  if(divisor<.72) return 0.;
  float2 q=direccion.xy*(escala/divisor)+semilla;
  float2 id=floor(q);
  float h=hash21(id);
  float2 delta=frac(q)-.22-.56*float2(hash21(id+7.),hash21(id-4.));
  float d=dot(delta,delta)*divisor*divisor;
  return smoothstep(.72,1.28,divisor)*smoothstep(.64,.97,h)*
    (.78+.22*sin(1.7*t+42.*h))*(exp(-d*255.)+.21*exp(-d*25.));
}
float estrellas(float3 direccion, float escala, float t) {
  return motas(direccion,escala,t,0.)+motas(-direccion,escala,t,42.7);
}

float3 materialVoz(float3 n, float t, float fuerza, float3 a, float3 b) {
  float3 q = local(n);
  q.xy = girar(.35+.14*sin(t*.37), q.xy);
  q.xz = girar(t*.39 + mirada.x*.42, q.xz);
  q.yz = girar(.22*sin(t*.43)+mirada.y*.36, q.yz);
  float3 tinta = float3(.015,.021,.041);
  float fresnel = pow(1.-n.z, 2.);
  float3 arco = .55+.45*cos(float3(0.,2.1,4.2)+n.z*14.+q.x*3.+t*.31);
  if (estilo < 7.5) {
    
    float3 cielo=local(esferaInterior(n.xy*.83));
    cielo.xz=girar(.09*t, cielo.xz);
    float3 fondo=local(esferaInterior(n.xy*.66));
    fondo.yz=girar(-.065*t, fondo.yz);
    float nube=fbm(cielo.xy*2.6+cielo.z+fbm(q.yz*3.));
    float3 miel = lerp(float3(1.,.47,.12),a,.34);
    tinta += miel*(.06+.8*pow(nube,3.)) + b*.17*pow(q.y*.5+.5,3.);
    tinta += (estrellas(cielo,8.,t)+.58*estrellas(fondo,14.,t))*
      float3(2.65,2.43,2.12)*(1.+fuerza);
    tinta += (arco+.38*miel)*pow(1.-n.z,1.35)*(.12+.48*nube);
  } else if (estilo < 8.5) {
    
    float pliegue = fbm(2.2*q.xy+q.z+.3*sin(t*.44+q.y*3.));
    float fase = 8.*pliegue + q.y*3. + n.z*4. + fuerza;
    float3 leche = lerp(a,b,.5+.5*cos(fase));
    tinta += (.34+.66*n.z)*(.68*leche+.24+.26*cos(fase+float3(0.,1.6,3.4)));
    tinta += float3(.7,.91,1.)*pow(.5+.5*cos(fase*1.8),12.)*.48;
  } else if (estilo < 9.5) {
    
    float2 v = girar(.55*sin(.53*t), local(n).xy);
    float onda = sin(4.*v.x+2.*t+q.z)*(.14+.24*fuerza);
    float paso = v.y - onda - .16*sin(3.*q.z+t);
    float cinta = exp(-5.*abs(paso));
    float hilo = pow(.5+.5*cos(108.*paso+4.*q.x),8.);
    tinta += lerp(a,b,smoothstep(-.4,.4,paso))*(.16+1.35*cinta);
    tinta += (.35+1.6*cinta)*hilo*(.4+.6*n.z)*lerp(float3(.7,1.,1.),b,.32);
  } else if (estilo < 10.5) {
    
    float veta = fbm(q.xy*2.4 + .9*q.z + t*.09);
    float h = q.y + .58*sin(4.*q.x+3.*veta+t*.4)+.24*q.z+fuerza*.18;
    float banda = .5+.5*sin(6.*h+3.*veta);
    tinta += lerp(.32*a,.46*b,banda)*(.23+.77*banda);
    tinta += float3(.74,.88,1.)*(smoothstep(.72,.99,banda)*.82+
      .52*exp(-30.*abs(banda-.48)));
  } else {
    
    float3 m = abs(q)/(abs(q.x)+abs(q.y)+abs(q.z));
    float3 celda = abs(frac(m*9.+.5)-.5);
    float linea = min(celda.x,min(celda.y,celda.z));
    float punto = min(length(celda.xy),min(length(celda.yz),length(celda.zx)));
    float pulsoRed = pow(.5+.5*cos(5.*q.y-2.*t+2.*q.z),5.);
    float3 red = lerp(a,b,.5+.5*q.x);
    tinta += red*(.1+.21*pulsoRed)+(.22+red)*(.26+pulsoRed+fuerza)*
      (.65*exp(-linea*26.)+1.55*exp(-punto*punto*100.))*(.3+.7*n.z);
  }
  float ventana = max(0.,dot(n,normalize(float3(-.54,.71,.46))));
  float destello = max(0.,dot(n,normalize(float3(.83,.31+.15*sin(t),.42))));
  return tinta*(1.+.28*fuerza) + (.28+.35*arco)*fresnel +
    float3(.88,.94,1.)*(.22*pow(ventana,18.)+.62*pow(ventana,135.)+
    (.48+fuerza)*pow(destello,95.));
}
float3 tenirCuerpo(float3 color, float mascara) {
  float luz = dot(clamp(color,0.,1.),float3(.299,.587,.114));
  float3 pigmento = tonoCuerpo.rgb * (.38 + .9*luz);
  float fuerza = tonoCuerpo.a * mascara * (1.-smoothstep(.52,1.,luz));
  return lerp(color, pigmento, .72*fuerza);
}

float3 iluminar(float3 base, float3 luz, float tacto) {
  if(modoCursor==3. || tacto<.001) return base+luz;
  float relieve=dot(base,float3(.26,.61,.13));
  if(modoCursor==2.) {
    float3 espectro=.5+.5*cos(float3(0.,2.1,4.2)+relieve*7.+tiempo*2.);
    return base*(1.+tacto*.42)+luz*(.40+1.1*relieve)*(.52+espectro);
  }
  return base*(1.+.32*tacto)+luz*(.56+base*.92+relieve*.62);
}

float4 figura(float2 uv) {
  
  float2 p = uv * 1.64;
  
  float2 vMouse=p-cursor.xy;
  float tacto=cursor.z*exp(-3.8*dot(vMouse,vMouse));
  float2 destellos=((float2)(0.));
  if(cursor.z>.001 && modoCursor>0.) {
    float2 molde=p;
    destellos=explorar(molde,vMouse,cursor.z);
    float interior=1.-smoothstep(.72,.99,length(p));
    p=lerp(p,molde,cursor.z*interior);
    if(modoCursor!=3.) destellos*=interior;
  }
  float r = length(p);
  float bordeCanvas = 1.0 - smoothstep(1.44, 1.63, r);
  if (bordeCanvas <= 0.001) {
    return ((float4)(0.0));
  }

  float t = tiempo;
  float respiro = 0.5 + 0.5 * sin(t * 1.15);
  float energia = clamp(voz, 0.0, 1.0);

  float3 baseOscura = lerp(superficie * lerp(0.45, 0.82, claro), float3(0.026, 0.030, 0.060), lerp(0.55, 0.18, claro));
  float3 primario = acento;
  float3 secundario = reflejoTema;
  float extra=min(1.,destellos.x+destellos.y);
  float3 chispa=destellos.x*primario+destellos.y*lerp(secundario,((float3)(1.)),.64);
  float3 brillo = lerp(primario, ((float3)(1.0)), 0.48);
  float3 prismA = lerp(primario, float3(0.32, 0.95, 1.0), 0.32);
  float3 prismB = lerp(secundario, float3(0.95, 0.56, 0.98), 0.32);

  if (estilo > 6.5) {
    float2 v = (p-.04*mirada)/(1.+.04*energia+.018*respiro);
    float d = length(v);
    float env = 1.-smoothstep(.99,1.005,d);
    float halo = exp(-9.*abs(d-1.))*(.29+.38*energia);
    float3 color = lerp(primario,secundario,.5+.4*v.y);
    if (env > 0.) {
      float3 normal = float3(v,sqrt(max(0.,1.-d*d)));
      color = materialVoz(normal,t,energia+.25*tacto,primario,secundario);
      color = tenirCuerpo(color,env);
    }
    float alfa = clamp(env+halo+extra,0.,1.)*bordeCanvas;
    return float4(clamp(iluminar(color,chispa,tacto),0.,1.)*alfa,alfa);
  }

  if (estilo > 2.5) {
    float2 v = girar(-.28 + mirada.x * .20, (p - .055 * mirada));
    float d = length(v);
    float ang = atan2(v.y,v.x + .00001);
    float z = sqrt(max(.0, 1.0 - d*d));
    float3 suelo=local(float3(v,z));
    float3 cielo=local(esferaInterior(v*.84));
    float borde = pow(1.0-z, 2.6);
    float env = 1.0 - smoothstep(.985,1.008,d);
    float contacto = cursor.z * exp(-6.5 * dot(vMouse,vMouse));
    float impulso = energia * .45 + contacto;
    float luz = .0;
    float opacidad = env;
    float3 tinta = lerp(primario, secundario, .5+.5*sin(ang+t*.55));
    float3 fondo = float3(.018,.021,.062);
    float3 resultado = fondo;
    float brilloPunto=estrellas(cielo,18.,t)*.82*env;

    if (estilo < 3.5) {
      
      float3 eje=plano(1.38-.095*mirada.y,0.);
      v=proyectar(v,eje);
      if(eje.z<0.) v.y=-v.y;
      ang=atan2(v.y,v.x+.00001);
      float a=abs(v.x);
      float elevacion=.065+.78*abs(eje.z);
      float arco = length(float2(v.x,v.y*(v.y>0. ? .93 : 1.42)));
      float disco = length(float2(v.x,v.y/elevacion));
      float banda = abs(disco-1.02);
      float velo = (1.-smoothstep(.0,.6,banda)) * (1.-smoothstep(-.18,.06,v.y));
      float curvatura = abs(arco-.83);
      float anillo = exp(-curvatura*9.) * smoothstep(-.01,.22,abs(v.y));
      float h = fbm(float2(a*2.-t*1.6+suelo.x+.55*suelo.z,(disco+sin(v.x*2.+t)*.05)*12.));
      float capa = sin(arco*127.+sin(ang*5.-t)*4.);
      float flujo = velo*(.35+h*1.5+.14*sin(disco*82.+h*4.)) + anillo*(.95+.24*capa);
      float sombra = 1.-smoothstep(.52,.54,d);
      float filo = exp(-abs(d-.545)*62.);
      float resplandor = exp(-abs(d-.78)*3.4);
      float centro = exp(-abs(v.y+.045+v.x*v.x*.075)*33.)*(1.-smoothstep(.2,1.52,a));
      luz = (flujo*(.82+.38*h) + centro*.95 + filo*(.85+.24*capa))*(1.+.36*impulso);
      tinta = lerp(secundario,primario,smoothstep(-1.25,.72,v.x));
      resultado = fondo + tinta*(luz+.26*resplandor) + float3(.96,.87,.77)*pow(max(.0,luz-.48),2.);
      resultado *= 1.-.95*sombra*(1.-smoothstep(.0,.56,velo+centro));
      opacidad = max(sombra,min(1.,luz*3.+resplandor*.78+brilloPunto));
    } else if (estilo < 4.5) {
      
      float2 q=suelo.xy+.16*mirada;
      resultado += float3(.04,.09,.18)*z + brilloPunto*.8;
      for(int k=0;k<3;k++) {
        float i = float(k);
        float x = q.x + .19*i + .25*sin(t*.55+i)+.37*suelo.z;
        float n = fbm(float2(x*3.+i,t*.3+i));
        float y = q.y + .31*sin(x*4.+t*.55+i) + .25*i - .22 + .34*(n-.5);
        float rayos = .42+.8*ruido(float2(x*63.,t+i));
        float cortina = exp(-abs(y)*(y>.0?4.3:26.))*rayos;
        float3 color = lerp(secundario,primario,.5+.48*sin(x*3.+i*2.+t*.47));
        resultado += color*cortina*(1.15+impulso+.42*rayos) + float3(.6,.98,1.)*exp(-abs(y)*65.)*.6;
      }
      resultado += borde*(tinta+.46) + ((float3)(.72))*pow(max(.0,dot(float3(v,z),normalize(float3(-.7,.4,.6)))),44.);
      float3 trayectoria = anilloOrbital(p,1.38,1.26+.2*mirada.y,-.44,t*.95,.011);
      luz = trayectoria.x+.75*trayectoria.z+trayectoria.y*(1.-env);
      resultado += (prismA+.53)*luz;
      opacidad += luz;
    } else if (estilo < 5.5) {
      
      float3 dir=local(float3(v/max(d,.001),0.));
      float2 campo=dir.xy+float2(.53,-.71)*dir.z;
      float n=fbm(campo*3.4+float2(d-t*.54,t*.27));
      float detalle=fbm(campo*(8.+n*4.)+float2(n-d*2.,t*.52));
      ang=atan2(campo.y,campo.x+.00001);
      float radio = .82 + .025*sin(ang*6.+t*2.) + .07*impulso;
      float delta = d-radio;
      float corona = max(.0,delta);
      float fuego = (n+.16)*detalle*3.*exp(-corona*(10.-6.*n));
      float filamento = exp(-abs(delta-(detalle-.42)*.29)*28.);
      float anillo = exp(-abs(delta)*72.);
      float disco = 1.-smoothstep(-.018,.01,delta);
      luz = (fuego+filamento*.52)*(1.-disco)+anillo+exp(-abs(delta)*12.)*.33;
      float3 sol = lerp(primario,secundario,.5+.5*sin(ang*2.+t*.7+detalle));
      resultado += sol*(luz*1.48 + .15*n) + float3(1.,.92,.85)*(anillo+pow(max(.0,luz-.61),2.));
      float plasma=fbm(suelo.xy*3.7+suelo.z*1.6+t*.14);
      resultado += sol*(.27+.48*impulso)*plasma*plasma*disco;
      opacidad = max(disco,min(1.,luz*2.2));
    } else {
      
      float3 eje=plano(.73+.14*mirada.y,0.);
      float2 disco=proyectar(v,eje);
      
      float alto=sqrt(.045+.955*eje.z*eje.z);
      float3 linea=local(float3(tangentePlano(eje),0.));
      float rumbo=atan2(.745*linea.y+.667*linea.z,linea.x+.00001);
      float2 q=girar(-rumbo, float2(disco.x,disco.y*eje.z/(alto*alto)));
      float radio = length(q);
      float giro = t*.32+3.55*log(radio+.13)+.25*impulso;
      q = girar(giro, q);
      float polvo = fbm(q*5.+t*.11);
      float brazo = exp(-abs(q.y+.24*(polvo-.48))*(7.+6.*polvo));
      float estrellaCentral = exp(-length(float2(disco.x,disco.y/sqrt(alto)))*6.);
      float surco = smoothstep(.25,.7,ruido(q*23.+polvo));
      float gas = (brazo+.34)*polvo*polvo*(3.35+1.42*surco)*exp(-abs(disco.y)*(1.-alto)/alto);
      float3 color = lerp(secundario,primario,.5+.5*sin(q.x*4.+polvo*2.));
      resultado += (color*gas+estrellaCentral*float3(2.9,2.4,2.1))*(1.+impulso);
      resultado += (brilloPunto*(.78+gas*1.7)+borde*.44)*(tinta+.57);
      float3 trayectoria = anilloOrbital(p,1.33,1.15+.12*mirada.y,.51,-t*.78,.009);
      luz = trayectoria.x+trayectoria.z+trayectoria.y*(1.-env);
      resultado += (prismB+.55)*luz;
      opacidad += luz + brilloPunto*.8;
    }
    float a = clamp(opacidad+extra,0.,1.)*bordeCanvas;
    resultado = tenirCuerpo(resultado,env);
    resultado = iluminar(resultado,chispa,tacto);
    return float4(clamp(resultado,0.,1.)*a,a);
  }

  float inc1 = 1.10 + mirada.y * 0.14;
  float rot1 = -0.32 + mirada.x * 0.11 + 0.07 * sin(t * 0.42);
  float inc2 = 1.24 - mirada.y * 0.10;
  float rot2Ang = 0.54 - mirada.x * 0.09 - 0.06 * cos(t * 0.34);

  float3 orb1 = anilloOrbital(p, 1.27 + 0.03 * respiro + 0.05 * energia, inc1, rot1, t * 1.05, 0.017);
  float3 orb2 = anilloOrbital(p, 1.46 - 0.02 * respiro + 0.04 * energia, inc2, rot2Ang, -t * 0.76 + 1.4, 0.013);

  if (estilo > .5) { orb1 = ((float3)(0.0)); orb2 = ((float3)(0.0)); }
  float pulseMask = extra * bordeCanvas;

  float3 ringBackCol = (lerp(primario, brillo, 0.35) * orb1.y * 0.72 + lerp(secundario, brillo, 0.30) * orb2.y * 0.50) * bordeCanvas;
  float ringBackA = clamp((orb1.y * 0.65 + orb2.y * 0.48) * bordeCanvas * lerp(0.75, 0.96, claro), 0.0, 1.0);

  float3 col = ringBackCol;
  float alpha = ringBackA;

  if (r < 1.015) {
    float alphaEsfera = 1.0 - smoothstep(0.978, 1.010, r);
    float rClamped = min(r, 0.9999);
    float z = sqrt(max(0.0, 1.0 - rClamped * rClamped));
    float3 normal = float3(p * (rClamped / max(r, 0.0001)), z);

    float giro = 0.26 * sin(t * 0.75) - 0.18;
    float3 materia = local(normal);
    float2 vidrio = girar(giro, (materia.xy + float2(.32,-.24)*(materia.z-z))) * (0.76 + 0.30 * z);

    float influencia = 0.0;
    float contactoLuz = 0.0;
    if (modoCursor==4. && cursor.z > 0.001) {
      float2 delta = p - cursor.xy;
      float distC = length(delta);
      contactoLuz = cursor.z * exp(-6.2 * distC * distC);
      influencia = cursor.z * (1.0 - smoothstep(0.05, 0.95, distC));
      float onda = sin(8.8 * distC - cursor.w);
      float torsion = influencia * (2.4 + 1.25 * onda);
      float2 remolino = girar(torsion, delta);
      vidrio += remolino - delta;
    }

    vidrio += mirada * 0.16;

    float disp = 0.022 + 0.026 * (1.0 - z) + 0.022 * energia;
    float cR = campoCaustico(vidrio + float2(disp, 0.0), t, energia, influencia, cursor);
    float cG = campoCaustico(vidrio, t, energia, influencia, cursor);
    float cB = campoCaustico(vidrio - float2(disp, -disp * 0.4), t, energia, influencia, cursor);

    float3 cintaRGB = float3(
      exp(-11.2 * abs(cR)),
      exp(-11.2 * abs(cG)),
      exp(-11.2 * abs(cB))
    );
    float3 filamentoRGB = float3(
      exp(-28.0 * abs(cR + 0.13 + 0.06 * sin(vidrio.y * 7.5 - t * 2.6))),
      exp(-28.0 * abs(cG + 0.13 + 0.06 * sin(vidrio.y * 7.5 - t * 2.6))),
      exp(-28.0 * abs(cB + 0.13 + 0.06 * sin(vidrio.y * 7.5 - t * 2.6)))
    );
    float flujo = exp(-4.0 * abs(cG + 0.08));
    float retorno = 0.62 * vidrio.x - vidrio.y + 0.46 + 0.26 * sin(vidrio.x * 3.8 - t * 1.25);
    float velo = exp(-5.2 * abs(retorno)) * smoothstep(-0.82, 0.72, vidrio.x);

    float luz = smoothstep(-0.35, 1.0, dot(normal, normalize(float3(-0.52 + mirada.x * 0.18, 0.74 - mirada.y * 0.16, 0.52))));
    float borde = pow(max(0.0, 1.0 - z), 2.35);
    float2 dirHalo = float2(cos(t * 0.85), sin(t * 0.85));
    float arco = smoothstep(0.10, 1.0, dot(normalize(p + 1e-4), dirHalo));
    float cristal = pow(max(0.0, dot(normal, normalize(float3(-0.42 + mirada.x * 0.22, 0.60 - mirada.y * 0.22, 0.68)))), 28.0);
    float filo = smoothstep(0.78, 0.985, r) * pow(max(0.0, dot(normalize(p + 1e-4), float2(-0.58, 0.81))), 3.0);

    float3 cuerpo = lerp(baseOscura * 0.92, lerp(baseOscura, primario, 0.32), luz);
    cuerpo = lerp(cuerpo, primario, clamp(flujo * (0.25 + 0.18 * energia) + borde * 0.24, 0.0, 0.85));
    cuerpo = lerp(cuerpo, secundario, velo * (0.42 + 0.18 * energia));

    float3 tintPrism = lerp(primario, secundario, 0.35 + 0.35 * sin(cG * 3.0 + t));
    cuerpo += cintaRGB * lerp(tintPrism, brillo, 0.55) * (0.56 + 0.28 * energia + 0.22 * respiro);
    cuerpo += filamentoRGB * lerp(prismA, ((float3)(1.0)), 0.52) * (0.40 + 0.24 * sin(vidrio.y * 6.0 + t * 2.8) + 0.20 * energia);

    float nodos=estrellas(local(esferaInterior(p*.81)),12.,t);
    cuerpo += brillo*nodos*smoothstep(.12,.72,z)*(.7+.35*energia);

    float3 irid = lerp(prismA, prismB, 0.5 + 0.5 * sin(atan2(p.y, p.x) * 2.0 + t * 0.95));
    cuerpo = lerp(cuerpo, lerp(irid, brillo, arco), borde * (0.40 + 0.42 * arco + 0.16 * energia));
    cuerpo += ((float3)(1.0)) * (cristal * lerp(0.72, 0.94, claro) + filo * 0.52);

    float rimCursor = cursor.z * borde * pow(max(0.0, dot(normalize(p + 1e-4), normalize(cursor.xy + 1e-4))), 2.0);
    cuerpo = lerp(cuerpo, brillo, clamp(rimCursor * 0.85 + contactoLuz * 0.24, 0.0, 0.75));

    if (estilo > 1.5) {
      float frente = vidrio.y * 11.0 + sin(vidrio.x * 4.0 + t * 1.7) * 1.55 + z * 5.0;
      float onda = 0.5 + 0.5 * sin(frente * 3.0 + t * 2.4);
      float3 tinte = lerp(acento, reflejoTema, 0.5 + 0.5 * sin(frente * 0.45 + t));
      cuerpo = lerp(cuerpo * 0.42, tinte, 0.35 + onda * 0.48) + brillo * pow(onda, 8.0) * (0.42 + energia * 0.44);
      cuerpo += ((float3)(cristal * 0.56 + filo * 0.39));
      float eco = sin(frente * 1.7 - t * 1.9 + vidrio.x * 4.);
      cuerpo += irid * pow(abs(eco), 26.) * (.14 + .34 * onda);
    } else if (estilo > .5) {
      float3 faceta = floor(materia * 6.0 + 0.5) / 6.0;
      float luz = sin(dot(faceta, float3(3.7,3.2,5.5)) + t);
      cuerpo = lerp(cuerpo, lerp(acento, reflejoTema, 0.5 + luz * 0.5), 0.58) * (0.74 + 0.36 * luz + borde * 0.45) + ((float3)(cristal * 0.72));
      float3 distancia = abs(frac(materia*6.)-.5);
      float arista = min(distancia.x,min(distancia.y,distancia.z));
      cuerpo += (brillo+.2) * exp(-arista*40.) * pow(max(0.,luz),4.) * .58;
    } else {
      float arcoLuz = pow(max(.0,sin(atan2(p.y,p.x)*3.-t*1.6)),6.);
      cuerpo += (irid+.3)*borde*(.2+.54*arcoLuz);
    }
    col = lerp(col, clamp(tenirCuerpo(cuerpo,1.), 0.0, 1.0), alphaEsfera);
    alpha = lerp(alpha, 1.0, alphaEsfera);
  }

  float3 ringFrontCol = (
    lerp(prismA, ((float3)(1.0)), 0.35) * orb1.x * (0.90 + 0.25 * energia)
    + ((float3)(1.0)) * orb1.z * (0.85 + 0.30 * energia)
    + lerp(prismB, ((float3)(1.0)), 0.28) * orb2.x * (0.68 + 0.22 * energia)
    + brillo * orb2.z * (0.72 + 0.25 * energia)
  ) * bordeCanvas;
  float3 pulseCol = chispa * bordeCanvas;

  float frontA = clamp((orb1.x * 0.85 + orb1.z * 0.92 + orb2.x * 0.65 + orb2.z * 0.75 + pulseMask * 0.85) * bordeCanvas, 0.0, 1.0);
  col = iluminar(col+ringFrontCol,pulseCol,tacto);
  alpha = clamp(alpha + frontA * lerp(0.82, 0.98, claro), 0.0, 1.0);

  return float4(clamp(col, 0.0, 1.0), alpha);
}

// A browser adds the light the figure gives off to what is behind it; here each color is by
// itself.
float4 orbe(Punto q) : SV_Target {
  float4 f = saturate(figura(q.uv));
  float alfa = max(f.a, max(f.r, max(f.g, f.b)));
  return float4(f.rgb / max(alfa, 1e-4), alfa);
}

// -- What is behind it ---------------------------------------------------------------------------

float rampa(float x, float a, float b) { return saturate((x - a) / (b - a)); }
// None up to `a`, all at `b`, none again from `c`.
float cresta(float x, float a, float b, float c) { return rampa(x, a, b) * (1. - rampa(x, b, c)); }
float vuelta(float2 p, float desde) { return frac(atan2(p.x, -p.y) / 6.2831853 - desde / 360.); }
float recta(float2 p, float2 lado, float grados) {
  float a = radians(grados);
  float2 d = float2(sin(a), -cos(a));
  return dot(p - lado * .5, d) / dot(abs(d), lado) + .5;
}
// The distance from `c` in an ellipse that reaches the farthest corner.
float lejos(float2 p, float2 lado, float2 c) {
  c *= lado;
  return length((p - c) / (max(c, lado - c) * 1.41421356));
}

float4 telon(Punto q) : SV_Target {
  float2 lado = fondo.yz / fondo.w;
  float2 p = float2(q.uv.x * .5 + .5, .5 - q.uv.y * .5) * lado;
  float2 c = p - lado * .5;
  float a = 0., b = 0., a2 = 0., b2 = 0.;
  int cual = (int)(fondo.x + .5);
  if (cual == 1) {
    float2 t = (frac(c / 22. + .5) - .5) * 22.;
    a = (1. - rampa(length(t), 1., 1.4)) * fuerza.x;
    b = (1. - rampa(lejos(p, lado, float2(.25, .10)), 0., .59)) * fuerza.y;
  } else if (cual == 2) {
    float y = p.y / lado.y;
    a = cresta(y, .41, .54, .544) * fuerza.x;
    b = cresta(y, .544, .55, .76) * fuerza.y;
    float r = fmod(p.y - lado.y * .55 + 900., 9.);
    a2 = y < .55 ? 0. : rampa(r, 7., 8.) * fuerza.z;
  } else if (cual == 3) {
    a = cresta(length((p - lado * float2(.08, 1.01)) / (lado * float2(.92, .67))), .58, .69, .70) * fuerza.x;
    b = cresta(length((p - lado * float2(1.15, -.12)) / (lado * float2(1.08, .75))), .60, .77, .78) * fuerza.y;
    float t = recta(p, lado, 135.);
    b2 = (1. - rampa(t, 0., .38)) * fuerza.y;
    a2 = rampa(t, .61, 1.) * fuerza.x;
  } else if (cual == 4) {
    float r = length(c / (lado * .5)) * lado.x * .5;
    a = cresta(fmod(r, 32.), 18., 19., 20.) * fuerza.z;
    float t = vuelta(c, 30.);
    a2 = cresta(t, 0., .185, .37) * fuerza.x;
    b = cresta(t, .37, .58, .79) * fuerza.y;
  } else if (cual == 5) {
    float t = recta(p, lado, 122.);
    a = cresta(t, .13, .29, .293) * fuerza.x;
    b = cresta(t, .70, .704, .93) * fuerza.y;
    t = recta(p, lado, 57.);
    b2 = (1. - rampa(t, 0., .30)) * fuerza.y;
    a2 = rampa(t, .67, 1.) * fuerza.x;
  } else if (cual == 6) {
    float2 m = float2(61., 59.), n = float2(37., 49.);
    b = 1. - rampa(length(frac(p / m) * m - m * float2(.20, .74)), .7, 1.3);
    a = 1. - rampa(length(frac(p / n) * n - n * float2(.70, .15)), .55, 1.);
    a2 = (1. - rampa(lejos(p, lado, float2(.13, .80)), 0., .51)) * fuerza.x;
    b2 = (1. - rampa(lejos(p, lado, float2(.85, .18)), 0., .56)) * fuerza.y;
  } else if (cual == 7) {
    float r = length((p - lado * float2(0., 1.12)) / (lado * float2(1.10, .72)));
    a = cresta(fmod(r, .06), .04, .0425, .046) * fuerza.x;
    r = length((p - lado * float2(1.05, -.09)) / (lado * float2(.90, .76)));
    b = cresta(fmod(r, .07), .05, .0525, .056) * fuerza.y;
  } else if (cual == 8) {
    a = (1. - rampa(frac(vuelta(c, 12.) * 30.) * 12., 0., 2.)) * fuerza.z;
    b = (1. - rampa(length(c) / length(lado * .5), 0., .72)) * fuerza.y;
  } else if (cual == 9) {
    float2 t = frac(c / 88. + .5) * 88. - 22.;
    float g = vuelta(t, 35.);
    a = max(1. - rampa(g, 0., .25), rampa(g, .75, 1.)) * fuerza.x;
    b = cresta(g, .25, .50, .75) * fuerza.y;
  }
  float r = length(c / (lado * .5));
  float hueco = lerp(1., r < .66 ? .6 * rampa(r, .24, .66) : lerp(.6, 1., rampa(r, .66, 1.)), fuerza.w);
  float3 col = superficie;
  col = lerp(col, reflejoTema, saturate(b2 * hueco));
  col = lerp(col, acento, saturate(a2 * hueco));
  col = lerp(col, reflejoTema, saturate(b * hueco));
  col = lerp(col, acento, saturate(a * hueco));
  // Without it these long, faint slopes show steps.
  float grano = frac(52.9829189 * frac(dot(q.lugar.xy, float2(.06711056, .00583715)))) - .5;
  return float4(col + grano / 255., 1.);
}
