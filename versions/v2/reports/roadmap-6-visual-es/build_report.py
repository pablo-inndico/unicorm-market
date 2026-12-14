"""Build an educational Spanish PDF; illustrative data only, no runtime imports."""
from pathlib import Path
from math import comb, sqrt
import json
import numpy as np
from reportlab.pdfgen import canvas
from reportlab.lib import colors
from reportlab.lib.pagesizes import A4
from reportlab.lib.styles import ParagraphStyle
from reportlab.platypus import Paragraph, Table, TableStyle
from reportlab.pdfbase import pdfmetrics
from reportlab.pdfbase.ttfonts import TTFont
from pypdf import PdfReader

ROOT = Path(__file__).resolve().parent
OUTPUT = ROOT / 'guia-visual-datos-y-matematicas-roadmap-6.pdf'
W, H = A4
M, CW = 42, A4[0] - 84
NAVY, TEAL, BLUE = '#142E3D', '#117D87', '#4167A5'
ORANGE, RED, GREEN = '#B56824', '#AE4451', '#327457'
INK, MUTED, LIGHT, RULE = '#263C47', '#647782', '#F2F6F7', '#DCE5E8'
FONTS = '/System/Library/Fonts/Supplemental/'
for name, filename in [('Body', 'Verdana.ttf'), ('Bold', 'Verdana Bold.ttf'),
                       ('Italic', 'Verdana Italic.ttf')]:
    pdfmetrics.registerFont(TTFont(name, FONTS + filename))
pdfmetrics.registerFontFamily('Body', normal='Body', bold='Bold', italic='Italic', boldItalic='Bold')
C = canvas.Canvas(str(OUTPUT), pagesize=A4, pageCompression=1)
C.setTitle('Del dato a la decisión — Guía visual del punto 6')
C.setAuthor('Market Intelligence Workstation')
C.setSubject('Datos de mercado, derivadas, ruido y evaluación explicados en español')
C.setKeywords('BTCUSDT, datos, derivadas, aceleración, Kalman, Hawkes, causalidad, Roadmap 6')
PAGE = 0
TITLES, MEASURES = [], []

def col(value):
    return colors.HexColor(value)

def rect(x, top, w, h, fill, stroke=None, radius=0):
    C.setFillColor(col(fill))
    C.setStrokeColor(col(stroke or fill))
    if radius:
        C.roundRect(x, H-top-h, w, h, radius, stroke=bool(stroke), fill=1)
    else:
        C.rect(x, H-top-h, w, h, stroke=bool(stroke), fill=1)

def line(x1, t1, x2, t2, color=RULE, width=1, dash=None):
    C.saveState()
    C.setStrokeColor(col(color)); C.setLineWidth(width)
    if dash: C.setDash(*dash)
    C.line(x1, H-t1, x2, H-t2)
    C.restoreState()

def down_arrow(x, top, length=14):
    line(x,top,x,top+length,MUTED,1)
    line(x,top+length,x-3,top+length-4,MUTED,1)
    line(x,top+length,x+3,top+length-4,MUTED,1)

def label(text, x, top, size=10, color=INK, font='Body', align='left'):
    C.setFillColor(col(color)); C.setFont(font, size)
    if align == 'right': C.drawRightString(x, H-top-size, text)
    elif align == 'center': C.drawCentredString(x, H-top-size, text)
    else: C.drawString(x, H-top-size, text)

def para(text, top, x=M, w=CW, size=11, color=INK, bold=False, leading=None):
    style = ParagraphStyle('p', fontName='Bold' if bold else 'Body', fontSize=size,
                           leading=leading or size*1.43, textColor=col(color), spaceAfter=0)
    p = Paragraph(text, style)
    _, height = p.wrap(w, H)
    assert top + height <= H-47, (PAGE, text[:80], top, height)
    p.drawOn(C, x, H-top-height)
    return top + height

def section(text, top):
    return para(text, top, size=15, bold=True, color=NAVY) + 9

def note(text, top, color=TEAL, w=CW, x=M):
    p = Paragraph(text, ParagraphStyle('n', fontName='Body', fontSize=10.2,
        leading=14.6, textColor=col(INK)))
    _, height = p.wrap(w-28, H)
    rect(x, top, w, height+22, LIGHT)
    rect(x, top, 3, height+22, color)
    p.drawOn(C, x+14, H-top-height-11)
    assert top+height+22 <= H-47, (PAGE, 'note overflow')
    return top+height+22

def table(headers, rows, top, widths=None, fontsize=9.4, row_min=0):
    widths = widths or [CW/len(headers)]*len(headers)
    body_style = ParagraphStyle('tb',fontName='Body',fontSize=fontsize,
        leading=fontsize*1.4,textColor=col(INK))
    head_style = ParagraphStyle('th',fontName='Bold',fontSize=fontsize,
        leading=fontsize*1.35,textColor=colors.white)
    data = [[Paragraph(str(v),head_style) for v in headers]] + [
        [Paragraph(str(v),body_style) for v in row] for row in rows]
    t = Table(data, colWidths=widths, hAlign='LEFT', minRowHeights=[28]+[row_min]*len(rows))
    t.setStyle(TableStyle([
        ('BACKGROUND',(0,0),(-1,0),col(NAVY)),('VALIGN',(0,0),(-1,-1),'TOP'),
        ('LEFTPADDING',(0,0),(-1,-1),9),('RIGHTPADDING',(0,0),(-1,-1),9),
        ('TOPPADDING',(0,0),(-1,-1),8),('BOTTOMPADDING',(0,0),(-1,-1),8),
        ('ROWBACKGROUNDS',(0,1),(-1,-1),[colors.white,col(LIGHT)]),
        ('LINEBELOW',(0,0),(-1,0),.6,col(NAVY)),
        ('LINEBELOW',(0,1),(-1,-1),.4,col(RULE)),
    ]))
    _, height = t.wrap(CW,H)
    assert top+height <= H-47, (PAGE,'table overflow',top,height)
    t.drawOn(C,M,H-top-height)
    return top+height

def page(kicker, title, subtitle=''):
    global PAGE
    if PAGE: C.showPage()
    PAGE += 1
    TITLES.append(title)
    rect(0,0,W,H,'#FFFFFF')
    label('GUÍA VISUAL  /  ROADMAP 6',M,21,8.1,MUTED,'Bold')
    label('02 · DICIEMBRE · 2026',W-M,21,8.1,MUTED,align='right')
    line(M,40,W-M,40)
    label(kicker.upper(),M,58,8.8,TEAL,'Bold')
    top = para(title,77,size=23,bold=True,color=NAVY,leading=29)+12
    if subtitle: top=para(subtitle,top,size=10.8,color=MUTED)+18
    line(M,H-41,W-M,H-41)
    label('Base v1.0.0 · Informe educativo · No activa operaciones',M,H-31,7.4,MUTED)
    label(f'{PAGE:02d}',W-M,H-32,9,TEAL,'Bold','right')
    C.bookmarkPage(f'p{PAGE}')
    C.addOutlineEntry(title,f'p{PAGE}',level=0,closed=False)
    return top

def simulated(top, text='Todos los valores de esta figura son inventados; no son datos reales de Binance.'):
    return para('EJEMPLO SIMULADO · '+text,top,size=8.1,color=MUTED,leading=11.4)

def chart(series, top, height=200, xlabel='Tiempo (s)', ylabel='Cambio (bps)',
          yrange=None, xrange=None, ticks=4, legend=True):
    """Render vector scientific plots with explicit axes and units."""
    left, right, upper, bottom = M+48, W-M-9, top+26, top+height-31
    xs=np.concatenate([np.asarray(s[0],float) for s in series])
    ys=np.concatenate([np.asarray(s[1],float) for s in series])
    xmin,xmax=xrange or (float(np.min(xs)),float(np.max(xs)))
    ymin,ymax=yrange or (float(np.min(ys)),float(np.max(ys)))
    if ymax==ymin: ymin-=1; ymax+=1
    if not yrange:
        pad=(ymax-ymin)*.12; ymin-=pad; ymax+=pad
    px=lambda x:left+(x-xmin)/(xmax-xmin)*(right-left)
    py=lambda y:bottom-(y-ymin)/(ymax-ymin)*(bottom-upper)
    if legend:
        lx=left
        for _,_,color,name in series:
            line(lx,top+7,lx+15,top+7,color,2)
            label(name,lx+20,top+1,8,color)
            lx+=pdfmetrics.stringWidth(name,'Body',8)+40
    label(ylabel,M,top+13,8.2,MUTED)
    for v in np.linspace(ymin,ymax,ticks):
        y=py(v);line(left,y,right,y,RULE,.55)
        lab=f'{v:.2f}'.rstrip('0').rstrip('.').replace('.',',')
        label(lab,left-8,y-5,7.5,MUTED,align='right')
    for v in np.linspace(xmin,xmax,5):
        x=px(v);line(x,bottom,x,bottom+3,MUTED,.5)
        label(f'{v:g}'.replace('.',','),x,bottom+6,7.5,MUTED,align='center')
    line(left,upper,left,bottom,MUTED,.7);line(left,bottom,right,bottom,MUTED,.7)
    if ymin<0<ymax:line(left,py(0),right,py(0),MUTED,.9,(2,2))
    for xx,yy,color,_ in series:
        C.setLineWidth(1.5);C.setStrokeColor(col(color));path=C.beginPath()
        for i,(x,y) in enumerate(zip(xx,yy)):
            if i==0:path.moveTo(px(float(x)),H-py(float(y)))
            else:path.lineTo(px(float(x)),H-py(float(y)))
        C.drawPath(path)
    label(xlabel,(left+right)/2,top+height-9,8,MUTED,align='center')
    return top+height+8

def bullets(items, top, size=11):
    for text in items:
        top=para('• '+text,top,size=size)+10
    return top

def source(text, top):
    return para(text,top,size=8,color=MUTED,leading=11.1)

def reference(number,title,url,meaning,top):
    top=para(f'<b>[{number}] {title}</b>',top,size=10.2)+5
    top=para(meaning,top,size=9.5)+4
    top=para(f'<link href="{url}" color="{TEAL}">{url}</link>',top,size=8,leading=11)+15
    return top

# 01 — Cover.
y=page('De la base de datos al punto 6','Del dato<br/>a la decisión',
       'Qué podemos entender del mercado, qué matemáticas tienen sentido y por qué más complejidad no siempre ayuda.')
y=para('Una guía paso a paso, sin dar por hecho que sabes trading, estadística ni cálculo.',y+8,size=14,color=TEAL)+24
for i,(name,desc,color) in enumerate([
    ('DATOS','Lo que observamos',TEAL),('MEDIDAS','Lo que calculamos',BLUE),
    ('EVALUACIÓN','Lo que aún debemos demostrar',ORANGE)]):
    x=M+i*(CW/3)
    rect(x,328,CW/3-8,101,LIGHT)
    label(f'0{i+1}',x+12,342,12,color,'Bold')
    label(name,x+12,369,10,color,'Bold')
    para(desc,390,x+12,CW/3-30,9.3)
    if i<2:
        ax=x+CW/3-7
        line(ax,378,ax+6,378,MUTED,1)
        line(ax+6,378,ax+3,375,MUTED,1)
        line(ax+6,378,ax+3,381,MUTED,1)
x=np.arange(60);curve=.012*x*x+.2*np.sin(x/3)
chart([(x,curve,TEAL,'Un movimiento inventado')],458,160,ylabel='Cambio ilustrativo (bps)')
y=note('<b>La idea central:</b> primero entender presión, liquidez y calidad. Después comprobar si esas medidas ayudan a anticipar algo. Una gráfica bonita o una derivada no hacen esa demostración.',650)
para('Incluye velocidad, aceleración, tercera derivada, ruido, filtros y herramientas que aparecían en V1. Ninguna se añade al sistema con este informe.',y+15,size=9.8,color=MUTED)

# 02 — Data versus metrics versus inference.
y=page('01 / Cómo leer el sistema','Cuatro preguntas diferentes',
       'La confusión más costosa es tratar una observación como si ya fuera una predicción.')
y=table(['Pregunta','Ejemplo sencillo','Qué significa'],[
    ('¿Qué llegó?','Se ejecutaron compras por 80.000 USDT.','Es un dato observado.'),
    ('¿Cómo lo resumo?','Compras menos ventas = +30.000 USDT.','Es una medida calculada.'),
    ('¿Qué podría pasar?','Un rango de movimiento durante los próximos diez minutos.','Es una estimación que debe validarse.'),
    ('¿Conviene actuar?','¿El movimiento compensa costes y riesgo?','Es una decisión posterior; no basta con acertar la dirección.'),
],y,widths=[114,196,CW-310],fontsize=10.1,row_min=66)+20
y=note('<b>Una analogía:</b> el termómetro mide temperatura. La velocidad a la que sube ayuda a describirla. Para saber si lloverá mañana necesitas algo más y debes comprobar tus pronósticos.',y)+19
y=section('Qué leer primero',y)
bullets(['Páginas 3–6: los datos y para qué sirven.','Páginas 7–12: derivadas y su principal peligro, el ruido.','Páginas 13–16: otras matemáticas y herramientas de V1.','Páginas 17–22: evaluación, prioridades y fuentes.'],y,size=10.6)

# 03 — Decision table.
y=page('02 / Con qué arrancar','Pocos grupos, bien entendidos',
       'Este es el orden recomendado para decidir el primer alcance del punto 6.')
y=table(['Información','Qué ayuda a entender','Recomendación'],[
    ('Libro de órdenes','Liquidez visible, separación entre precios de compra y venta, desequilibrio.','ARRANCAR'),
    ('Operaciones ejecutadas','Presión de compra/venta que realmente se ejecutó.','ARRANCAR'),
    ('Cambios de liquidez','Dónde se reduce o repone la profundidad disponible.','ARRANCAR'),
    ('Volatilidad y actividad','Si el movimiento actual ocurre en un entorno tranquilo o agitado.','ARRANCAR'),
    ('Spot y perpetuo','Concordancia o divergencia entre dos mercados alineados.','DESPUÉS'),
    ('Funding, basis e interés abierto','Condiciones de financiación y cambios de participación observada.','CONTEXTO'),
    ('Liquidaciones y ratios','Actividad parcial y composición de poblaciones reportadas.','SECUNDARIO'),
    ('RPI y herramientas avanzadas','Información adicional, si tiene calidad y aporta algo distinto.','INVESTIGAR'),
],y,widths=[134,266,CW-400],fontsize=9.35)+17
note('<b>Arrancar no significa abrir operaciones.</b> Significa comparar una referencia sencilla —libro y contexto— con otra que añade flujo y liquidez. Las demás fuentes pueden seguir visibles sin convertirse en señales.',y)

# 04 — Book.
y=page('03 / Libro de órdenes','La fila de compradores y vendedores',
       'El libro muestra órdenes visibles disponibles. Pueden cambiar antes de ejecutarse.')
label('COMPRADORES · BID',M,y,10,TEAL,'Bold');label('VENDEDORES · ASK',M+CW/2+8,y,10,ORANGE,'Bold')
for i,(bp,bq,ap,aq) in enumerate(zip([100000,99990,99980,99970],[4,3,3,2],[100010,100020,100030,100040],[2,2,2,2])):
    yy=y+28+i*35
    rect(M,yy,110*(bq/4),25,'#E1F0EE');label(f'{bp:,.0f}  ·  {bq} BTC'.replace(',','.'),M+7,yy+6,9.1)
    rect(M+CW/2+8,yy,110*(aq/4),25,'#F6EBDD');label(f'{ap:,.0f}  ·  {aq} BTC'.replace(',','.'),M+CW/2+15,yy+6,9.1)
simulated(y+177)
y=section('Dos números básicos',y+204)
y=table(['Medida','Ejemplo','Para qué sirve'],[
    ('Precio medio','(100.000 + 100.010) / 2 = 100.005 USDT','Referencia entre la mejor compra y venta; no es un precio de ejecución asegurado.'),
    ('Diferencia compra/venta','100.010 − 100.000 = 10 USDT, aproximadamente 1 bps','Describe una parte de la fricción al negociar.'),
    ('Desequilibrio','Aproximadamente 1,2 M frente a 0,8 M de profundidad en USDT → 0,20','Indica predominio visible en el tramo observado. No es una probabilidad del 20%.'),
],y,widths=[112,180,CW-292],fontsize=9.5)+17
note('Más profundidad no equivale a más certeza. Analizar L1000 permite ver más libro que L20, pero no vemos órdenes ocultas ni sabemos si todas esas órdenes permanecerán.',y)

# 05 — Trades and liquidity.
y=page('04 / Hechos y cambios','Una orden anunciada no es una compra',
       'Combinar lo ejecutado con la respuesta del libro aporta más contexto que mirar un solo número.')
for i,(txt,amount,color) in enumerate([('Compras agresivas',80000,TEAL),('Ventas agresivas',50000,ORANGE)]):
    yy=y+5+i*48;label(txt,M,yy,10,color,'Bold')
    rect(M+155,yy,amount/80000*244,23,color);label(f'{amount/1000:.0f}.000 USDT',M+405,yy+4,9)
y+=116
y=para('<b>En el mismo intervalo:</b> 80.000 − 50.000 = +30.000 USDT de flujo neto. El desequilibrio es 30.000 / 130.000 = <b>0,23</b>. Describe predominio comprador ejecutado; no significa 23% de probabilidad de subida.',y,size=10.8)+15
top=y
chart([(np.arange(6),[100,80,60,70,90,95],BLUE,'Profundidad compradora')],top,185,
      ylabel='Miles de USDT visibles',xlabel='Instantes del ejemplo')
y=simulated(top+190)+15
y=note('<b>Lo interesante es la respuesta:</b> si hay muchas compras pero el precio apenas avanza y la venta visible se repone, puede haber un candidato a absorción. También puede haber desalineación o factores que no observamos: no identifica a un gran fondo.',y)+16
para('Una reducción de profundidad, por sí sola, no permite separar cancelaciones y ejecuciones. Los agregados tampoco revelan cada operación individual. [1, 3, 4]',y,size=9.8,color=MUTED)

# 06 — Other inputs.
y=page('05 / El contexto','Qué añade cada fuente adicional',
       'Estos datos ayudan a interpretar el entorno. No tienen que convertirse en otro indicador obligatorio.')
y=table(['Fuente','Explicación sencilla','Límite que debemos conservar'],[
    ('Volatilidad rápida/lenta','El tamaño de las sacudidas ahora y en una ventana más amplia.','Que haya más movimiento no determina si subirá o bajará.'),
    ('Spot / perpetuo','Comparar precios relacionados para observar diferencias.','Solo sirve si los datos están suficientemente sincronizados.'),
    ('Mark / index / basis','Referencias y desviaciones entre precios.','Una desviación no es una oportunidad de arbitraje demostrada.'),
    ('Funding','Tasa y condiciones de financiación; sus topes e intervalo.','Un tope no es el pago que ocurrirá ni una predicción de precio.'),
    ('Interés abierto','Cambios relativos entre muestras comparables.','No identifica quién abrió qué lado ni prueba una exposición exacta en USDT.'),
    ('Liquidaciones','Observaciones públicas de actividad forzada.','La fuente es parcial; puede repetir cantidades acumuladas. No reconstruye el total ni un mínimo garantizado.'),
    ('Ratios y RPI','Poblaciones específicas y liquidez/ejecución con sus reglas.','RPI inclusivo no significa RPI exclusivo. Los ratios no identifican dinero institucional.'),
],y,widths=[112,188,CW-300],fontsize=9.4)+18
note('Ya adquirir un dato y demostrar que mejora un análisis son dos logros diferentes. Por eso algunos datos se mantienen como contexto aunque estén disponibles.',y)

# 07 — Derivative ladder.
y=page('06 / Derivadas, sin misterio','Precio, velocidad, aceleración…',
       'Piensa en un coche. La analogía ayuda a entender las medidas; no convierte al mercado en una máquina física.')
y=table(['Orden','En un coche','En una serie de mercado'],[
    ('Nivel','Dónde está.','Precio o nivel de una medida.'),
    ('1ª derivada','Qué tan rápido cambia su posición.','Velocidad aproximada del cambio: por ejemplo, bps por segundo.'),
    ('2ª derivada','Cómo cambia su velocidad.','Aceleración aproximada: bps por segundo al cuadrado.'),
    ('3ª derivada','Cómo cambia su aceleración.','Cambio de aceleración, a veces llamado «jerk»: bps por segundo al cubo.'),
],y,widths=[88,185,CW-273],fontsize=10,row_min=65)+21
y=note('<b>La primera pregunta es «derivada de qué».</b> Puede ser del precio, del desequilibrio o de la intensidad del flujo. No son la misma medida y sus unidades cambian.',y)+20
bullets(['Una velocidad positiva dice que la medida ha aumentado en la ventana usada.','Una aceleración positiva dice que esa velocidad ha aumentado.','Ninguna garantiza que el siguiente movimiento continúe igual.'],y,size=10.9)

# 08 — Worked differences.
y=page('07 / Un ejemplo con números','La primera derivada: velocidad',
       'Usaremos un punto cada segundo para no mezclar aritmética con interpretación.')
toy=np.array([0,1,3,6,10],float)
y=table(['Tiempo (s)','Precio inventado (USDT)','Cambio desde el inicio (bps)','Velocidad (bps/s)'],[
    ('0','100.000','0','—'),('1','100.010','1','1'),('2','100.030','3','2'),
    ('3','100.060','6','3'),('4','100.100','10','4'),
],y,widths=[78,145,171,CW-394],fontsize=9.7)+18
y=para('Cambio desde el inicio = <b>10.000 × (precio / precio inicial − 1)</b>. La referencia inicial se mantiene fija. Entre el segundo 2 y el 3, el cambio pasa de 3 a 6 bps: (6 − 3) / (3 − 2) = <b>3 bps/s</b>.',y)+13
y=note('<b>Qué es 1 bps:</b> 0,01%. Con un precio inicial inventado de 100.000 USDT, un aumento de 10 USDT equivale a 1 bps. No es el dinero que ganarías: eso depende también del tamaño de tu posición y los costes.',y)+19
y=para('Fórmula de lectura: <b>velocidad ≈ cambio de la medida / tiempo transcurrido</b>. No estamos derivando una curva perfecta; estimamos cambios entre observaciones.',y,size=10.6)+12
simulated(y,'El precio inicial, los precios siguientes y sus tiempos son exclusivamente didácticos.')

# 09 — Acceleration versus direction.
y=page('08 / La segunda derivada','Subir más despacio no es bajar',
       'Este es uno de los errores más fáciles de cometer al mirar una aceleración.')
t=np.arange(5);decel=np.array([0,4,7,9,10],float)
chart([(t,decel,TEAL,'Nivel que sigue subiendo')],y,170,ylabel='Cambio (bps)',xlabel='Tiempo (s)')
chart([(t[1:],np.diff(decel),ORANGE,'Velocidad que disminuye')],y+178,170,ylabel='Velocidad (bps/s)',xlabel='Tiempo (s)',yrange=(0,5))
y=simulated(y+357)+14
y=para('Las velocidades son <b>4, 3, 2 y 1 bps/s</b>: todas positivas. La aceleración es <b>−1 bps/s²</b>. El precio todavía sube, pero cada vez gana menos por segundo.',y)+14
note('Una aceleración negativa puede describir pérdida de fuerza. No demuestra un giro. Y una aceleración positiva también puede aparecer mientras el precio cae cada vez menos rápido.',y,color=ORANGE)

# 10 — Jerk.
y=page('09 / La tercera derivada','Cuándo cambia la aceleración',
       'Puede describir cambios bruscos del ritmo, pero suele ser mucho más sensible al ruido.')
y=table(['Tiempo','Cambio (bps)','Velocidad','Aceleración','3ª derivada'],[
    ('0 s','0','—','—','—'),('1 s','1','1','—','—'),
    ('2 s','4','3','2','—'),('3 s','10','6','3','1'),('4 s','20','10','4','1'),
],y,widths=[75,110,110,110,CW-405],fontsize=9.6)+12
y=para('Velocidad en bps/s; aceleración en bps/s²; tercera derivada en bps/s³. Cada paso usa un segundo. Los resultados se sitúan en el instante del último dato usado: hacen falta 2, 3 y 4 observaciones, respectivamente.',y,size=9.2,color=MUTED)+18
y=para('Aquí la aceleración pasa de <b>2 a 3 a 4</b>. Como aumenta una unidad por segundo, la tercera derivada vale <b>+1</b>. En el ejemplo anterior, con aceleración constante, valdría cero.',y)+20
y=note('<b>Mi recomendación:</b> no comenzar el punto 6 con la tercera derivada. Primero comprobar una velocidad suavizada; después estudiar si la aceleración añade información distinta. La tercera necesita una justificación todavía más fuerte.',y,color=ORANGE)+20
bullets(['Más derivadas usan más diferencias y amplifican errores de medición.','El «jerk» no es una alarma anticipada de giro garantizada.','Que pueda calcularse con cuatro puntos no demuestra que sea útil.'],y,size=10.5)
simulated(735)

# 11 — Noise amplification.
y=page('10 / El peligro principal','El ruido crece al derivar',
       'Una pequeña irregularidad casi invisible en el precio puede dominar sus diferencias sucesivas. [8]')
rng=np.random.default_rng(6006);tt=np.arange(81);clean=.05*tt+.0004*tt**2
noisy=clean+rng.normal(0,.13,len(tt))
for order,title,unit in [(0,'Nivel','bps'),(1,'Primera diferencia','bps/s'),(2,'Segunda diferencia','bps/s²'),(3,'Tercera diferencia','bps/s³')]:
    chart([(tt[order:],np.diff(clean,n=order),TEAL,'Sin ruido añadido'),
           (tt[order:],np.diff(noisy,n=order),ORANGE,'Con ruido añadido')],
          y+order*121,112,ylabel=title+' · '+unit,xlabel='s',ticks=3)
y=simulated(y+488,'La curva limpia se conoce porque inventamos los datos. Cada panel tiene sus propias unidades y escala.')+11
note('No compares las alturas de paneles con unidades distintas. Observa cómo la serie naranja se separa de su propia referencia: el ruido puede parecer una sucesión de aceleraciones y frenadas.',y,color=ORANGE)

# 12 — Causal smoothing.
y=page('11 / Filtrar sin hacer trampas','Suavizar ayuda, pero llega con retraso',
       'Para operar en tiempo real solo puede utilizarse lo que ya había llegado en ese instante.')
raw=np.where(tt<35,0.,5.)+rng.normal(0,.22,len(tt))
ema=np.empty_like(raw);ema[0]=raw[0]
for i in range(1,len(raw)):ema[i]=.18*raw[i]+.82*ema[i-1]
chart([(tt,raw,'#A1AFB4','Observado'),(tt,ema,TEAL,'Media exponencial causal')],y,220,ylabel='Nivel inventado (bps)')
y=simulated(y+226)+18
y=para('La línea suavizada reduce saltos pequeños, pero tarda en incorporar el cambio real. Elegir cuánto suavizar es elegir un compromiso entre <b>ruido y retraso</b>, no mejorar gratis.',y)+17
y=table(['Método','Qué aporta','Qué debemos vigilar'],[
    ('Media exponencial','Promedia pasado reciente dando más peso a lo nuevo.','La ventana/escala debe ser explícita. Con tiempos irregulares no basta con contar mensajes.'),
    ('Polinomio local hacia atrás','Ajusta una curva usando solo observaciones pasadas y estima su pendiente.','Orden, duración, cobertura y error; no necesita predecir con ese polinomio.'),
    ('Filtro centrado','Puede parecer muy limpio en una gráfica histórica.','Si utiliza puntos posteriores, no estaba disponible en ese momento. Solo es válido con su retraso real declarado.'),
],y,widths=[127,175,CW-302],fontsize=9.3)+16
source('Savitzky–Golay [9] motiva el ajuste local. Una ventana centrada o filtrar hacia delante y atrás usa futuro si se publica sin retraso. Al iniciar un filtro también hay calentamiento: pocas observaciones no equivalen a una ventana completa.',y)

# 13 — Correct measurement.
y=page('12 / Medir bien antes de interpretar','Tres reglas para cualquier derivada',
       'Antes de añadir una fórmula, hay que saber qué cantidad, qué tiempo y qué calidad representa.')
y=table(['Regla','Ejemplo','Consecuencia'],[
    ('Definir la cantidad','Precio en bps respecto a una referencia fija, o desequilibrio como razón.','La pendiente de uno no tiene las mismas unidades ni significado que la del otro.'),
    ('Usar el tiempo real','Un salto de 1 bps en 1 segundo no es lo mismo que en 10 segundos.','No contar mensajes como segundos. Un dato ausente o una caché repetida no demuestra movimiento cero; invalidar huecos.'),
    ('Declarar la ventana','Promediar 2 segundos o 30 segundos da pendientes distintas.','No comparar valores con ventanas diferentes ni confundir contexto con horizonte de predicción.'),
],y,widths=[113,200,CW-313],fontsize=10,row_min=77)+18
y=note('<b>Unidades del ejemplo:</b> v = Δx / Δt, a = Δv / Δt, j = Δa / Δt. Aquí Δt se expresa en segundos para facilitar la lectura; el sistema conserva sus unidades internas canónicas. Con tiempos irregulares se necesitan fórmulas o ajustes que los respeten.',y)+21
y=para('Si usamos puntos igualmente espaciados y ruido independiente de tamaño σ, la desviación del error de la diferencia de orden n es:',y)+9
y=para('<b>σ × √C(2n,n) / h<super>n</super></b>',y,size=15,color=TEAL)+12
para('C(2n,n) es un coeficiente combinatorio y h el paso temporal. Para n=1,2,3 aparecen √2, √6 y √20, con unidades diferentes. Reducir h amplifica el error. Supone ruido aditivo independiente de igual varianza en x; las diferencias solapadas quedan correlacionadas. No es una fórmula de volatilidad del mercado.',y,size=10)

# 14 — Legacy recovery.
y=page('13 / Lo que aparecía antes','Ideas de V1 que vale la pena entender',
       'Se inspeccionaron como referencia. No se han migrado ni modificado módulos de V1.')
y=table(['Herramienta encontrada','Explicación sin jerga','Qué haría ahora'],[
    ('Kalman','Combinar una expectativa y una observación ruidosa, teniendo en cuenta su incertidumbre.','Candidato posterior para filtrar; ajustar supuestos. Su incertidumbre interna no equivale a probabilidad de acertar una subida.'),
    ('Hawkes','Medir si los eventos tienden a aparecer en ráfagas que elevan temporalmente la actividad esperada.','Posponer. Necesita tipos de eventos, calibración y estabilidad; mucha actividad no determina dirección.'),
    ('Velocidad / aceleración y resumen «SDE»','Describir cambio, variación y ritmo con un estado actualizado.','Estudiar versión causal sencilla. El nombre SDE no acredita un modelo estocástico calibrado.'),
    ('Absorción / eficiencia del flujo','Relacionar cuánto se compra/vende con cuánto se mueve el precio.','Investigar una sola definición después de la referencia básica; no identificar intención oculta.'),
    ('Persistencia / resiliencia','Observar cuánto dura una condición y cómo se recupera el libro tras un deterioro.','Candidatos descriptivos útiles si no duplican las medidas actuales.'),
],y,widths=[115,203,CW-318],fontsize=9.5)+19
note('En V1 había resúmenes con coeficientes fijos y valores de «confianza» ligados a conteos o varianzas. Eso no demuestra una probabilidad calibrada. Se puede reutilizar una idea sin copiar sus supuestos ni su etiqueta de confianza.',y,color=ORANGE)

# 15 — Advanced tools.
y=page('14 / Otras matemáticas posibles','Qué problema resuelve cada herramienta',
       'La pregunta útil no es «¿cuál es más avanzada?», sino «¿qué error concreto me ayuda a reducir?».')
y=table(['Herramienta','Como si fuera algo cotidiano','Aporte y límite'],[
    ('Normalización robusta','Comparar la temperatura de hoy con lo habitual para esta época.','Hace comparables escalas y detecta desviaciones. Una distancia grande no obliga a volver a la media; si la escala es cero, no inventar una división.'),
    ('CUSUM','Acumular pequeñas desviaciones, como llenar un vaso poco a poco.','Puede detectar un cambio persistente que un salto aislado no revela. Umbral y falsas alarmas deben medirse. [11]'),
    ('Autocorrelación','Comprobar cuánto se parece una medida a sus propios valores recientes.','Describe persistencia. No prueba causalidad ni rentabilidad.'),
    ('Correlación entre fuentes','Ver si una medida suele moverse antes o junto a otra.','Puede estudiar confirmación; relojes, retrasos y muestreo pueden fabricar aparentes adelantos.'),
    ('Entropía','Medir si los tipos de eventos están repartidos o domina uno.','Describe concentración/diversidad según la definición elegida. Poca entropía no significa una dirección segura.'),
    ('Modelo lineal / logístico','Combinar pocas medidas y comprobar sus resultados.','Es una referencia interpretable; sus pesos deben ajustarse y validarse, no decidirse para que una gráfica quede bien.'),
    ('PCA / modelos profundos','Comprimir muchas medidas o aprender relaciones más flexibles.','Posponer con un conjunto inicial pequeño. Complejidad y ajuste no son pruebas de valor.'),
],y,widths=[125,180,CW-305],fontsize=9.35)+16
note('Prioridad: una buena comparación de referencia aporta más que añadir siete herramientas simultáneamente. Cada candidata debe justificar su información adicional, coste de cálculo y retraso.',y)

# 16 — Change and Hawkes illustration.
y=page('15 / Actividad y cambios de régimen','Detectar un cambio no es saber su dirección',
       'Dos ideas diferentes: un desplazamiento persistente de una medida y una ráfaga de eventos.')
z=np.r_[np.zeros(35),np.full(46,.8)] + rng.normal(0,.15,81)
g=np.zeros_like(z)
for i in range(1,len(z)):g[i]=max(0,g[i-1]+z[i]-.2)
chart([(tt,z,BLUE,'Medida normalizada')],y,145,ylabel='Unidades relativas')
chart([(tt,g,TEAL,'Acumulación CUSUM'),(tt,np.full(81,6),ORANGE,'Umbral ilustrativo')],
      y+152,145,ylabel='Acumulación',xlabel='Tiempo (s)')
y=simulated(y+304)+17
y=para('<b>CUSUM:</b> tras varias desviaciones del mismo signo, la acumulación cruza un umbral. En este ejemplo k=0,2 y el umbral es 6; son valores inventados, no parámetros aprobados para BTCUSDT.',y,size=10.5)+16
y=note('<b>Hawkes responde a otra pregunta:</b> después de varios eventos cercanos, ¿aumenta temporalmente la intensidad esperada de nuevos eventos? Ayuda a estudiar ráfagas, pero no convierte actividad en «el precio subirá». [12]',y)+16
para('Un detector puede avisar tarde o dar falsas alarmas. El beneficio se comprueba frente a una referencia, en datos posteriores y con el mismo retraso que tendría en vivo.',y,size=10.4)

# 17 — Scenarios.
y=page('16 / Cómo puede ayudarte','Leer combinaciones, no buscar una luz mágica',
       'Son descripciones de casos inventados, no reglas de entrada ni probabilidades operativas.')
y=table(['Situación','Lectura posible','Lo que todavía falta'],[
    ('Compras ejecutadas + precio avanza + venta visible se agota','La presión y la respuesta del libro son compatibles con continuación.','Duración de la señal, incertidumbre y comprobación futura; costes y Risk van después.'),
    ('Compras intensas + precio casi quieto + venta se repone','Candidato a absorción o baja eficiencia del flujo.','Descartar desalineación, otras causas y cobertura incompleta. No identificar un actor oculto.'),
    ('Precio aún sube + velocidad baja + spread crece','El avance continúa, pero con deterioro del ritmo o la liquidez.','No confundir desaceleración con giro confirmado.'),
    ('Contexto lento estable + cambio rápido adverso','Puede ser una perturbación breve o el comienzo de un cambio mayor.','Conservar el desacuerdo y observar su persistencia; no reescribir la tesis en cada evento.'),
    ('Datos atrasados o hueco en el libro','La calidad no permite sostener la lectura.','Mostrar no disponible. Añadir matemáticas no repara el dato ausente.'),
],y,widths=[172,179,CW-351],fontsize=9.6)+20
note('El sistema debe decirte qué ve, qué contradice esa lectura y cuándo deja de ser válida. «No sé» puede ser una salida correcta; rellenarla con una cifra da una falsa sensación de precisión.',y)

# 18 — Forecast ranges.
y=page('17 / Probabilidad y rangos','Qué significa decir «un intervalo del 80%»',
       'Una estimación útil debe expresar incertidumbre y demostrar que sus rangos se comportan como anuncia. [6]')
pred=np.linspace(-1,3,10);outcomes=pred+np.array([.2,-.6,.8,1.8,-.4,.6,-1.7,.3,-.2,.5])
for i,(mid,out) in enumerate(zip(pred,outcomes)):
    top=y+22+i*24;lo,hi=mid-1,mid+1
    left=M+95;scale=52
    label(f'Caso {i+1}',M,top-5,8.5,MUTED)
    line(left+(lo+3)*scale,top,left+(hi+3)*scale,top,BLUE,5)
    C.setFillColor(col(TEAL if lo<=out<=hi else ORANGE))
    C.circle(left+(out+3)*scale,H-top,3,stroke=0,fill=1)
line(M+95,y+255,M+95+7*52,y+255,MUTED,.6)
for value in [-3,-1,1,3,4]:
    label(str(value),M+95+(value+3)*52,y+259,7.5,MUTED,align='center')
label('Movimiento (bps)',M+95+3.5*52,y+273,8,MUTED,align='center')
label('Línea: rango anunciado     Punto: resultado posterior',M,y+290,9,MUTED)
y=simulated(y+310,'Ocho de diez puntos quedan dentro; diez casos solo ilustran el concepto, no validan el modelo.')+18
y=para('Si anunciamos un 80%, los resultados posteriores deberían ser compatibles con esa cobertura en los contextos validados. Pero un rango enorme puede cubrir casi todo sin ayudar. También medimos <b>su amplitud y una puntuación que penalice errores</b>.',y)+17
note('Un rango del precio al final de diez minutos no dice si antes tocó un stop. Acertar la dirección tampoco demuestra que el movimiento cubra comisiones y deslizamiento. La evaluación de caminos y la economía son problemas separados.',y,color=ORANGE)

# 19 — Validation.
y=page('18 / Cómo lo comprobamos','Primero evaluar; después ver qué ocurrió',
       'Ningún número de pruebas técnicas sustituye la comprobación de resultados posteriores.')
segments=[('AJUSTAR','Aprender con datos anteriores',TEAL),('CALIBRAR','Fijar rangos y parámetros',BLUE),('EVALUAR','Observar resultados nuevos',ORANGE)]
for i,(name,desc,color) in enumerate(segments):
    xx=M+i*CW/3;rect(xx,y,CW/3-8,95,LIGHT);label(name,xx+10,y+12,10,color,'Bold')
    para(desc,y+37,xx+10,CW/3-29,10)
y+=121
y=bullets(['La referencia sencilla usa libro y contexto. La candidata añade pocas medidas de flujo y liquidez.','Se comparan en los mismos momentos elegibles y con el mismo horizonte.','Si elegimos una combinación después de ver sus resultados, necesita otra evaluación posterior: no vale validar sobre lo que ya miramos.','Los huecos, datos futuros, muestras solapadas y periodos sin representación deben quedar identificados.'],y,size=10.7)
y=note('<b>Tiempo real de evaluación:</b> 500 intervalos de diez minutos sin solaparse representan al menos <b>83 horas y 20 minutos</b>, sin contar ajuste, calibración ni exclusiones. Miles de mensajes por segundo no son miles de resultados independientes a diez minutos.',y)+19
para('El estudio propuesto puede conservar filas compactas y resúmenes acotados en memoria. No exige guardar todo el libro ni generar decenas de GB. Si los datos no bastan dentro del presupuesto, el resultado es «inconcluso», no una prueba interminable.',y,size=10.7)

# 20 — Architecture.
y=page('19 / Proteger lo que funciona','La nueva capa usa la base; no se mete en ella',
       'Es una separación de responsabilidades para poder cambiar el análisis sin reconstruir la adquisición.')
stages=[('BASE ACTUAL','Recibir, ordenar, comprobar y medir los datos',TEAL),
        ('PUBLICACIÓN','Datos y medidas con calidad, tiempos e identidad',BLUE),
        ('ANÁLISIS OPCIONAL','Describir escenarios y estimar solo lo validado',ORANGE),
        ('EXPLICACIÓN','Mostrar razones, incertidumbre y límites',TEAL)]
for i,(name,desc,color) in enumerate(stages):
    yy=y+i*91;rect(M+31,yy,CW-62,67,LIGHT);rect(M+31,yy,4,67,color)
    label(name,M+47,yy+10,10,color,'Bold');para(desc,yy+30,M+47,CW-95,10.4)
    if i<3:down_arrow(W/2,yy+73,12)
y+=382
y=note('Si el análisis tarda, falla o se desactiva, la base debe seguir recibiendo y procesando datos. El TUI muestra la publicación; no calcula señales. Todos usan la misma configuración aceptada para la sesión.',y)+17
para('El punto 6 propone análisis y explicaciones. El punto 7 añade el control de riesgo; el 8, la economía y ejecución simulada. Este PDF no cambia el programa ni habilita operaciones.',y,size=10.8)

# 21 — Recommended order.
y=page('20 / Decisión recomendada','Qué añadir primero y qué dejar fuera',
       'Un orden prudente permite saber qué mejora el sistema y qué solo lo vuelve más complicado.')
y=table(['Etapa','Qué haría','Qué exigiría'],[
    ('1 · REUTILIZAR','Libro + contexto + flujo ejecutado + cambios de liquidez.','Calidad y alineación; comparar con libro/contexto solos.'),
    ('2 · UNA CANDIDATA','Velocidad causal suavizada de una medida bien definida.','Unidades y ventana explícitas; ruido, retraso y valor adicional medidos.'),
    ('3 · SI APORTA','Aceleración, respuesta al flujo o recuperación del libro.','Una hipótesis a la vez y datos posteriores nuevos.'),
    ('4 · INVESTIGAR','Kalman, CUSUM, Hawkes u otra herramienta con un problema concreto.','Calibración, estabilidad, coste y comparación independiente.'),
    ('POSPONER','Tercera derivada, muchos indicadores, redes profundas y modelos muy flexibles.','Solo reconsiderar ante una ventaja medible que lo justifique.'),
    ('NO AFIRMAR','Intenciones ocultas, cola exacta o volumen total de liquidaciones.','Nuestros datos actuales no identifican esos hechos.'),
],y,widths=[109,221,CW-330],fontsize=9.5)+19
y=note('<b>Esto no amplía automáticamente el alcance aprobado.</b> La primera propuesta del punto 6 sigue siendo una referencia pequeña. Las derivadas y herramientas adicionales se presentan para decidir si merece la pena investigarlas, no para implementarlas todas.',y)+18
para('Resultado deseado: entender mejor qué está ocurriendo, reconocer cuándo una lectura pierde validez y medir si añade información. La rentabilidad, si existe, requiere además una evaluación económica y de riesgo posterior.',y,size=10.6)

# 22 — Glossary.
y=page('21 / Diccionario de bolsillo','Diez palabras que ya puedes leer',
       'Úsalo cuando una etiqueta del informe o del TUI parezca más complicada de lo que realmente es.')
y=table(['Palabra','Traducción práctica'],[
    ('bps','Puntos básicos: 1 bps = 0,01%.'),
    ('Spread','Separación entre la mejor compra y la mejor venta.'),
    ('Flujo agresor','Operaciones que toman la liquidez disponible al ejecutarse.'),
    ('Liquidez','Cantidad disponible para negociar en el tramo de precios observado.'),
    ('Volatilidad','Tamaño/variación de las sacudidas; no es una dirección.'),
    ('Derivada','Estimación de cuánto cambia una cantidad por unidad de tiempo.'),
    ('Ruido','Variación que puede ocultar la relación que intentamos medir.'),
    ('Causal en el tiempo','Solo usa lo que ya estaba disponible. No demuestra causalidad económica.'),
    ('Calibración','Comprobar si probabilidades y rangos se comportan como anuncian.'),
    ('Fuera de muestra','Evaluación posterior que no se utilizó para escoger o ajustar la propuesta.'),
],y,widths=[129,CW-129],fontsize=10.1)+20
note('Las gráficas de este documento son ejemplos simulados y las recomendaciones son propuestas de investigación. «Disponible» describe datos o cálculos; «validado» exige evidencia adicional para un uso y un horizonte concretos.',y)

# 23 — Academic references.
y=page('22 / Fuentes académicas','De dónde salen las ideas',
       'Los papers respaldan preguntas y métodos. No garantizan que funcionen en BTCUSDT o en nuestro horizonte.')
refs=[
('1','Cont, Kukanov y Stoikov · The Price Impact of Order Book Events','https://arxiv.org/abs/1011.6402','Formación de precios y flujo/profundidad. Relación principalmente contemporánea, no una estrategia futura demostrada.'),
('2','Gould y Bonart · Queue Imbalance as a One-Tick-Ahead Price Predictor','https://arxiv.org/abs/1512.03492','Desequilibrio y próximo movimiento de precio en acciones. No equivale a predecir diez minutos.'),
('3','Xu, Gould y Howison · Multi-Level Order-Flow Imbalance','https://arxiv.org/abs/1907.06230','Estudio de flujo por niveles y cambios contemporáneos del precio.'),
('4','Kolm, Turiel y Westray · Deep Order Flow Imbalance','https://doi.org/10.1111/mafi.12413','Resumen del editor: entradas de flujo y horizonte efectivo corto; no se reprodujo su estudio.'),
('5','Corsi · HAR-RV, 2009','https://doi.org/10.1093/jjfinec/nbp001','Motiva escalas de volatilidad. No demuestra dirección ni las ventanas concretas de nuestro sistema.'),
('6','Gneiting y Raftery · Strictly Proper Scoring Rules','https://sites.stat.washington.edu/raftery/Research/PDF/Gneiting2007jasa.pdf','Puntuaciones para evaluar distribuciones y rangos, no solo aciertos de dirección.'),
('7','Arnott, Harvey y Markowitz · A Backtesting Protocol','https://people.duke.edu/~charvey/Research/Published_Papers/SSRN-id3275654.pdf','Disciplina de investigación y control del sobreajuste.'),
]
for item in refs:y=reference(*item,y)

# 24 — Math and institutional references.
y=page('23 / Matemáticas e instituciones','Filtrar, diferenciar y validar',
       'Las publicaciones institucionales explican prácticas públicas, no sus señales privadas ni una fórmula secreta.')
refs=[
('8','Ahnert y Abel · Numerical differentiation: local versus global methods','https://arxiv.org/abs/physics/0510176','Errores al estimar derivadas de datos medidos. Trabajo general; no acredita ventaja de trading.'),
('9','Savitzky y Golay · Smoothing and Differentiation, 1964','https://doi.org/10.1021/ac60214a047','Ajuste local y diferenciación; referencia bibliográfica/editor. En vivo debemos preservar causalidad.'),
('10','Kalman · Linear Filtering and Prediction Problems, 1960','https://doi.org/10.1115/1.3662552','Estimación de estados bajo supuestos. La incertidumbre del filtro no es probabilidad de acierto de una operación.'),
('11','Page · Continuous Inspection Schemes, 1954','https://doi.org/10.1093/biomet/41.1-2.100','Referencia de detección acumulativa de cambios. Umbrales del gráfico: exclusivamente ilustrativos.'),
('12','Bacry, Mastromatteo y Muzy · Hawkes Processes in Finance','https://arxiv.org/abs/1502.04592','Revisión de intensidad y agrupamiento de eventos. Actividad no determina dirección.'),
]
for item in refs:y=reference(*item,y)
y=section('Práctica pública de gestores',y)
for title,url in [
    ('Man AHL / Oxford-Man: microestructura y simulación','https://www.man.com/insights/simulating-financial-markets'),
    ('Man Group: riesgos de sobreajuste','https://www.man.com/insights/overfitting-and-its-impact-on-the-investor'),
    ('Acadian: validar frente a referencias sencillas','https://www.acadian-asset.com/investment-insights/systematic-methods/machine-learning-in-quant-investing-revolution-or-evolution'),
    ('Two Sigma: disciplina ante hipótesis y cambios de régimen','https://www.twosigma.com/articles/ai-in-investment-management-2026-outlook-part-ii/'),
]:
    y=para(f'• <link href="{url}" color="{TEAL}">{title}</link>',y,size=9.5)+9

assert PAGE == 24
assert np.allclose(np.diff(toy),[1,2,3,4])
assert np.allclose(np.diff(toy,n=2),[1,1,1])
assert np.allclose(np.diff(toy,n=3),[0,0])
assert np.allclose(np.diff([0,1,4,10,20],n=3),[1,1])
assert sum(abs(outcomes-pred)<=1)==8
C.save()
reader=PdfReader(OUTPUT)
assert len(reader.pages)==24
fulltext='\n\n'.join(page.extract_text() for page in reader.pages)
for word in ['aceleración','Kalman','Hawkes','SIMULADO','83 horas','1 bps']:
    assert word.lower() in fulltext.lower(),word
(ROOT/'guia-visual-texto-es.txt').write_text(fulltext,encoding='utf-8')
(ROOT/'document-info.json').write_text(json.dumps({
    'pages':24,'language':'es','simulated_figures':True,'live_market_requests':0,
    'runtime_changes':False,'source_baseline':'v1.0.0 / 44fa177a',
    'titles':TITLES,'pdf_bytes':OUTPUT.stat().st_size,
    'numeric_examples_verified':True,
},ensure_ascii=False,indent=2)+'\n')
print(json.dumps({'pdf':str(OUTPUT),'pages':24,'bytes':OUTPUT.stat().st_size},ensure_ascii=False))
