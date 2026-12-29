<!--
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/11/22 01:35:03.615756
+ Revised: 	2026/12/29 10:16:51.160196
-->

# Política de privacidad · Renar

Para publicar en <https://renar.app/es/privacy/>. Este archivo es la fuente; la
página es `renar-frontend/landing/es/privacy/index.html` y debe actualizarse en
el mismo cambio. Revisado los días 21 y 22 de noviembre de 2026 en una revisión
con perfil de abogado, que el titular aceptó como revisión jurídica.

_Última actualización: 29 de diciembre de 2026_

Ambas versiones lingüísticas de este documento tienen el mismo valor; si difieren, se aplica la más favorable para ti.

## Quiénes somos

Renar («Renar», «nosotros») es un gestor personal de seguimiento de películas, series,
anime y libros, que gestiona una persona física bajo el nombre comercial Breren. Esta política
abarca las aplicaciones de Renar, para móviles, para Windows y para la web, y el servicio de backend, y
te proporciona la información exigida por los artículos 13 y 14 del Reglamento General
de Protección de Datos (RGPD) y por la normativa española de protección de datos, la
Ley Orgánica 3/2018, de 5 de diciembre, de Protección de Datos Personales y garantía de
los derechos digitales (LOPDGDD). Es información para ti, no un contrato.

**Responsable del tratamiento:** Breren, nombre comercial de una persona física
de España. Contacto para cualquier asunto relacionado con tus datos:
privacy@renar.app. No hemos designado delegado de protección de datos, ya que la ley no
lo exige para un servicio de nuestro tamaño y naturaleza.

## Qué datos recogemos

**Información de la cuenta.** Nombre de usuario, dirección de correo electrónico (y,
mientras la cambias, la nueva dirección pendiente de confirmación) y contraseña, que se
almacena únicamente como un hash con sal (bcrypt): nunca almacenamos ni podemos recuperar
tu contraseña en texto plano. Los códigos de un solo uso que te enviamos por correo
electrónico también se almacenan solo como hashes y caducan a los 15 minutos. Con cada código
guardamos un hash de la dirección a la que se envió, para que nadie pueda hacer que reciba
demasiados. Conservamos
también la fecha de creación de tu cuenta, cuándo cambiaste tu contraseña por última vez, el
momento en que marcaste la casilla de
registro que acepta los Términos del servicio y esta política y confirma que tienes 14 años
o más, y, si creas códigos de invitación, qué códigos creaste. Anotamos hasta cuándo tienes
premium, si tienes o has pedido la marca de verificación, si puedes escribir reseñas, si tu
cuenta está suspendida, y cuándo te avisamos, en la aplicación y por correo electrónico, de que
cambiaron los Términos o esta política. De forma opcional: un avatar
de perfil y una imagen de fondo que subas. Toda imagen subida se recodifica en nuestro
servidor, lo que elimina los metadatos incrustados, como los datos de la cámara o la
ubicación.

**Testers de la prueba cerrada.** Si nos diste tu dirección de correo electrónico para probar
Renar antes de su lanzamiento, la guardamos en una lista para que tu cuenta reciba el
agradecimiento a los testers (premium de por vida y una marca junto a tu nombre, que los demás
usuarios pueden ver) cuando confirmes esa dirección. Sale de la lista en ese momento, o cuando
nos pidas que la quitemos. Tu cuenta conserva entonces la fecha en que te hiciste tester.

**Autenticador.** Si activas un autenticador (obligatorio en las cuentas con rol de
moderador o administrador), guardamos su secreto cifrado (AES-256-GCM, con una clave
guardada fuera de la base de datos), el intervalo del último código que usaste (para que el
mismo código no pueda usarse dos veces) y tus diez códigos de recuperación solo como hashes,
cada uno marcado en cuanto se usa. Desactivar el autenticador, o eliminar tu cuenta, los
borra. Al activarlo se cierra la sesión en tus demás dispositivos: para ello guardamos el
momento y un hash del token de inicio de sesión del dispositivo que usaste, hasta que elimines
tu cuenta. Si vinculas un teléfono con la aplicación de administración, guardamos su nombre, su
clave pública y cuándo se vinculó, se confirmó y se usó por última vez, hasta que lo quites o
pierdas el rol.

**Datos de la biblioteca.** Los títulos que sigues, su estado de visionado y cuándo cambió cada estado, tus valoraciones
(incluidas las valoraciones por temporada y por episodio), notas, un enlace opcional que
asocies a una entrada, favoritos, el progreso por episodio, y tu historial de visionados y
de re-visionados con sus fechas, el desfase horario (respecto a UTC) de tu dispositivo en ese momento y, si lo indicas, en qué lo viste (una televisión, un ordenador, una tableta, un móvil o un cine) y de qué plataforma o fuente venía. Si estableces un póster, un fondo o una imagen de episodio
personalizados (una función premium), esa imagen también se almacena. También tus listas,
las insignias que consigues y tu racha diaria, y las notificaciones dentro de la aplicación que
creamos sobre nuevos episodios de los títulos que sigues, insignias y cambios en los Términos o
en esta política.

En los libros: las páginas que has leído, el número de páginas de tu ejemplar si lo indicas,
qué edición tienes (si la eliges, escribes o escaneas su ISBN, o la deducimos nosotros) y tus
relecturas. Los datos de una edición (ISBN, editorial, año, idioma, número de páginas) vienen
de Open Library y los comparten todos los que tienen esa edición.

**Importaciones.** Si importas una exportación de TV Time o de Renar, leemos el archivo para
crear tus entradas de biblioteca, listas y comentarios y, si es de Renar, también tus ajustes,
reseñas, seguidos, bloqueos e imágenes, y no conservamos el archivo en sí. Conservamos un
resumen de tu última importación (cuántos títulos, episodios, comentarios, etc. se añadieron o
se dejaron fuera, cualquier error y hasta 20 nombres de títulos que no encontramos) hasta que
importes de nuevo o elimines tu cuenta. Para hacer coincidir
los títulos, enviamos a TMDB, TheTVDB y Open Library los nombres o identificadores de las series,
películas y libros que contenga el archivo (nunca los datos de tu cuenta).

**Preferencias.** Idioma de visualización, tema y otros ajustes de la aplicación (por ejemplo,
si se muestran los títulos originales, las opciones de disposición de la pantalla de inicio o
los colores). Se almacenan para que te acompañen en tu cuenta en todos tus dispositivos.

**Datos de uso y seguridad.**

- Tu dirección IP se trata en cada petición para aplicar límites de peticiones y detectar abusos (por ejemplo, intentos de acceso por fuerza bruta o registros automatizados de spam). Nuestra base de datos solo almacena las direcciones IP que han enviado tráfico abusivo, con el número de infracciones y el motivo; algunas de ellas están bloqueadas. Nuestros archivos de registro contienen la dirección IP de cada petición.
- Registramos la hora de cada inicio de sesión y de tu última actividad, y mantenemos contadores por cuenta de cuántas peticiones ha hecho tu cuenta a cada parte del servicio y en cada día. Están vinculados a tu cuenta; los usamos para operar, proteger y dimensionar el servicio, nunca para publicidad ni para elaborar perfiles.
- Nuestro servidor escribe archivos de registro técnicos (fecha y hora, dirección IP, dirección solicitada y resultado, y detalles de errores, que pueden incluir tu nombre de usuario o tu ID de usuario) para detectar fallos e investigar abusos.

**Contenido visible para otras personas usuarias.** Las demás personas usuarias de Renar
que hayan iniciado sesión pueden ver: tu perfil (nombre de usuario, avatar, fondo, colores,
la insignia y las marcas junto a tu nombre, fecha de alta, número de seguidores, personas que sigues, títulos seguidos, tiempo total de
visionado, las insignias que consigues viendo títulos y tu racha diaria); tu biblioteca (todos sus títulos, no solo los más recientes, con su estado, valoración y progreso,
si es favorito, la edición y las imágenes que elegiste, y cuándo lo añadiste y lo cambiaste por
última vez; las notas y el enlace que asocies a una entrada, y cuándo lo viste por última vez, solo
son visibles para ti); tu actividad en la
biblioteca, mostrada en las fuentes de actividad de tus seguidores; tus reseñas y comentarios;
y a quién sigues y quién te sigue. Tus listas son privadas. No hay ningún ajuste que oculte tu
perfil o tu biblioteca, pero tú y una persona a la que bloquees no podéis ver los del otro. No pongas en estos campos nada que
quieras mantener en privado.

**Bloqueos y denuncias.** Si bloqueas a otra persona usuaria, almacenamos que la bloqueaste y
cuándo, para que su contenido permanezca oculto para ti (y el tuyo para ella) hasta que la
desbloquees. Si denuncias un comentario, una reseña o un perfil, almacenamos quién denunció
qué, cuándo y el motivo que hayas escrito, para que un moderador pueda examinarlo. Ninguno de
estos datos se muestra a otras personas usuarias: la persona que bloqueas o denuncias no es
informada. Si moderamos un contenido o una cuenta, enviamos por correo electrónico a la persona
usuaria afectada y a todas las que lo denunciaron la decisión y sus motivos, y conservamos un
registro de la decisión: su motivo y la nota del moderador, el nombre de usuario afectado, quién la
tomó, quién denunció, una copia de cualquier texto eliminado recortada a 300
caracteres y cualquier reclamación sobre ella. Si no encontramos nada incorrecto, solo reciben el
correo quienes denunciaron. En ambos casos, las denuncias en sí se eliminan en cuanto un moderador
ha decidido.

**Lo que no recogemos.** No usamos SDK publicitarios, analíticas de terceros ni píxeles de
seguimiento, y no recogemos tu ubicación, tus contactos ni tu identificador publicitario. No
vendemos tus datos a nadie.

**Cookies y almacenamiento en el dispositivo.** No usamos cookies de seguimiento. La aplicación
guarda en tu dispositivo tu token de inicio de sesión y algunos ajustes para que sigas con la
sesión iniciada; esto es estrictamente necesario para el servicio que solicitaste. Cloudflare
puede establecer cookies de seguridad estrictamente necesarias.

**Cámara.** En Android, la aplicación puede usar tu cámara para escanear el código de barras
de un libro, solo cuando se lo pides. El código se lee en tu teléfono: no se guarda ni se
envía ninguna foto, solo el ISBN leído, que luego se busca como uno escrito.

## Por qué tratamos estos datos y con qué base jurídica

- **Para prestar el servicio** (tu cuenta, la confirmación del correo electrónico, la biblioteca, las listas, las funciones sociales, las importaciones, las exportaciones, las notificaciones, las funciones premium y las preferencias): es necesario para ejecutar el contrato que tenemos contigo (artículo 6, apartado 1, letra b), del RGPD).
- **Para mantener el servicio seguro y disponible** (límites de peticiones, la comprobación del registro contra bots, los bloqueos de IP, los registros de inicio de sesión, los archivos de registro, las copias de seguridad, y evitar que el nombre de usuario de una cuenta eliminada pueda ser ocupado de inmediato): nuestro interés legítimo en protegerte a ti, a otras personas usuarias y al servicio frente a la apropiación de cuentas, el spam y los ataques (artículo 6, apartado 1, letra f), del RGPD).
- **Para operar y mejorar el servicio** (contadores de uso por cuenta y registros de errores, usados para encontrar y corregir problemas y planificar la capacidad): nuestro interés legítimo en un servicio fiable y en funcionamiento (artículo 6, apartado 1, letra f), del RGPD).
- **Para moderar contenidos y tramitar denuncias, reclamaciones y notificaciones de contenidos ilícitos**: nuestras obligaciones legales en virtud del Reglamento de Servicios Digitales (DSA) (artículo 6, apartado 1, letra c), del RGPD) y nuestro interés legítimo en una comunidad segura (artículo 6, apartado 1, letra f), del RGPD).
- **Para cumplir la ley** (por ejemplo, atender una orden válida de un tribunal o de una autoridad, conservar los registros que debemos conservar): obligación legal (artículo 6, apartado 1, letra c), del RGPD).

Puedes oponerte al tratamiento basado en nuestro interés legítimo (véase «Tus derechos»).
Facilitarnos tu nombre de usuario, tu dirección de correo electrónico y tu contraseña es
obligatorio para crear una cuenta; sin ellos no podemos prestar el servicio. Todo lo demás
es opcional. No tomamos decisiones sobre ti basadas únicamente en un tratamiento automatizado
que produzca efectos jurídicos o efectos significativos similares; los bloqueos automáticos de
IP actúan sobre tráfico abusivo, se limitan en el tiempo salvo que el abuso continúe, y una
persona puede revisarlos a petición tuya.

## Quién recibe tus datos

Prestadores de servicios que tratan datos por cuenta nuestra, en virtud de contratos de
encargo del tratamiento (artículo 28 del RGPD):

- **Hetzner Online GmbH** (Alemania): aloja el servidor y la base de datos donde se almacenan los datos de tu cuenta y de tu biblioteca.
- **Cloudflare, Inc.** (EE. UU.): todo el tráfico hacia Renar pasa por la red de Cloudflare (DNS, TLS, protección frente a DDoS), por lo que Cloudflare ve tu dirección IP y los metadatos de las peticiones. El registro usa **Cloudflare Turnstile**, una comprobación contra bots que trata tu dirección IP y señales del navegador o del dispositivo para distinguir a las personas de los bots.
- **Brevo (Sendinblue SAS)** (Francia): envía nuestros correos electrónicos: códigos de confirmación, avisos de que se ha cambiado el correo de tu cuenta, decisiones de moderación y cambios en los Términos o en esta política. Recibe tu dirección de correo electrónico y el mensaje, que puede citar un texto que eliminamos.

**Google** distribuye la aplicación de Android a través de Google Play y trata datos sobre tu
descarga y tu dispositivo con arreglo a su propia política de privacidad, como responsable del
tratamiento independiente.

**Las demás personas usuarias** ven el contenido descrito en «Contenido visible para otras
personas usuarias». **Los tribunales y las autoridades** reciben datos solo cuando la ley nos
obliga a compartirlos. No vendemos tus datos ni los compartimos con nadie más.

## Servicios de terceros que usamos para obtener metadatos de contenido

Para mostrar pósteres, títulos, listas de episodios y otros metadatos de las películas, series y
libros que sigues, nuestro servidor consulta:

- **The Movie Database (TMDB)**: para películas y series, el texto que escribes en una búsqueda y los identificadores de los títulos y las personas que abres
- **TheTVDB**: se usa solo como alternativa para identificar títulos que TMDB no puede hacer coincidir, sobre todo durante las importaciones de TV Time
- **Open Library** (del Internet Archive): para los libros, el texto que escribes al buscar un libro, el ISBN que escribes o escaneas y los identificadores de los libros, ediciones y portadas que abres
- **Wikidata** (de la Fundación Wikimedia): para saber qué películas y series se basan en qué libros, solo con los identificadores de esos títulos

Estas consultas se hacen por título o identificador, no por tu información personal de la cuenta:
no enviamos tu correo electrónico, tu nombre de usuario ni tu contraseña a estos servicios, y las
imágenes las descarga nuestro servidor, de modo que tu dispositivo no contacta con ellos. Las
políticas de privacidad de estos servicios rigen cómo tratan las peticiones que les enviamos.

**Comprobación de actualizaciones desde tu dispositivo.** La aplicación de Windows comprueba si hay una versión más reciente preguntando directamente a
GitHub (api.github.com) y GitLab (gitlab.com), no a nuestro servidor, y descarga de ahí la
actualización. Esas peticiones llevan tu dirección IP y la versión de la aplicación (como
`User-Agent: Renar/<versión>`), nunca los datos de tu cuenta. La aplicación de Android
pregunta a nuestro servidor. Las políticas de privacidad de GitHub y GitLab rigen esas
peticiones.

## Cuánto tiempo los conservamos

- **Cuenta, biblioteca, contenido social y preferencias:** mientras exista tu cuenta. Al eliminar tu cuenta (en la aplicación, en nuestra página web de eliminación de cuentas o mediante una solicitud a privacy@renar.app) se inicia un período de gracia de 30 días, durante el cual tu cuenta permanece activa y visible para los demás, y volver a iniciar sesión cancela la eliminación. Después, eliminamos tu registro de usuario y todas las entradas de biblioteca, el historial de visionado, las valoraciones, las reseñas, los comentarios (uno con respuestas de otras personas queda como «comentario eliminado» vacío y sin tu nombre, para conservar esas respuestas), las listas, los seguimientos, los bloqueos, las denuncias hechas por ti o sobre ti, las notificaciones, los registros de inicio de sesión y de uso, las imágenes y las preferencias.
- **Cuentas no confirmadas:** se eliminan a los 14 días si la dirección de correo electrónico nunca se confirma.
- **Horas de inicio de sesión y recuentos diarios de peticiones:** se eliminan a los 400 días, o con tu cuenta si es antes. El recuento de peticiones a cada parte del servicio se conserva mientras exista tu cuenta.
- **Códigos de un solo uso** que te enviamos por correo, y el hash de la dirección: se eliminan en los dos días siguientes a su caducidad.
- **Exportaciones de datos** que solicites: se eliminan automáticamente a los 7 días (1 día para las cuentas premium).
- **Notificaciones:** hasta que las borres, quites el título del que tratan o elimines tu cuenta. El registro de los nuevos episodios de los que te avisamos se borra a los 30 días.
- **Denuncias:** hasta que la persona denunciante las retire, un moderador decida sobre ellas (también cuando se desestiman), se elimine el contenido denunciado o se elimine cualquiera de las dos cuentas.
- **Registros de moderación** (decisiones, motivos, textos eliminados, quién denunció, reclamaciones): mientras la medida sea aplicable y durante hasta 6 meses después, para que pueda ser impugnada, o más tiempo si es necesario para una reclamación judicial. En un texto eliminado o una denuncia desestimada, los 6 meses cuentan desde la decisión. Si eliminas tu cuenta, los registros dejan de decir que denunciaste algo.
- **Registros de abuso relativos a direcciones IP:** los contadores de infracciones se eliminan 30 días después de la última infracción; los bloqueos permanentes duran hasta que los levantemos.
- **Archivos de registro del servidor:** se crea un archivo nuevo cada día y se elimina a los 30 días.
- **Copias de seguridad:** las copias diarias de la base de datos se conservan 14 días, en el servidor y en una copia bajo nuestro control en la UE. Esa copia también contiene las imágenes, pero no las exportaciones de datos, y conserva 14 días las imágenes que se eliminen. La copia hecha antes de cada actualización del servidor también se conserva en él 14 días. De este modo, los datos eliminados desaparecen de ellas en un plazo de 14 días.
- **Nombres de usuario liberados:** cuando se elimina una cuenta, conservamos únicamente su nombre de usuario anterior y la fecha para el período de espera del nombre de usuario (30 días salvo que lo cambiemos), para que nadie más pueda registrarlo de inmediato. No se conserva nada más sobre la cuenta, salvo las decisiones de moderación que le afecten y lo que contengan los archivos de registro y las copias de seguridad, durante los plazos indicados arriba. Si fuiste moderador o administrador, tu nombre de usuario también se conserva con las decisiones que tomaste, durante el mismo plazo, y con los códigos de invitación que creaste, hasta que los borremos. Cuando cambias tu nombre de usuario, el que dejas se reserva durante el mismo tiempo, junto con a quién pertenecía, para que puedas recuperarlo.

## Tus derechos

En virtud del RGPD tienes derecho a:

- **Acceder** a los datos personales que tenemos sobre ti
- **Rectificar** los datos inexactos (la mayoría de ellos ya puedes editarlos directamente en los ajustes de tu perfil)
- **Suprimir** tu cuenta y los datos asociados, lo que puedes hacer directamente en la aplicación, en nuestra página web de eliminación de cuentas o contactando con privacy@renar.app
- **Exportar** tus datos en un formato portable (disponible en la aplicación)
- **Limitar** el tratamiento en los casos que prevé la ley
- **Oponerte** al tratamiento basado en nuestro interés legítimo, por motivos relacionados con tu situación particular

Para ejercer cualquiera de estos derechos, usa las opciones de la aplicación cuando estén
disponibles o contáctanos en privacy@renar.app. Respondemos en el plazo de un mes, que puede
prorrogarse otros dos meses en caso de solicitudes complejas (te lo comunicaremos si es así),
y podemos pedirte que confirmes que eres titular de la cuenta. Ejercer tus derechos es gratuito.

Tienes derecho a presentar una reclamación ante una autoridad de protección de datos: en
España, la Agencia Española de Protección de Datos (AEPD, <https://www.aepd.es>, C/ Jorge Juan
6, 28001 Madrid), o la autoridad del país de la UE donde vives o trabajas. Agradeceríamos la
oportunidad de resolverlo primero contigo en privacy@renar.app.

## Menores

Debes tener al menos 14 años para usar Renar, la edad a partir de la cual la ley española
(artículo 7 de la LOPDGDD) te permite decidir sobre tus propios datos, o más si la ley de tu
país fija una edad superior. No recogemos a sabiendas datos personales de menores de esa edad.
Si crees que un menor de la edad mínima ha creado una cuenta, contacta con nosotros en
privacy@renar.app y la eliminaremos.

## Almacenamiento y seguridad de los datos

Las contraseñas se almacenan como hashes con sal, nunca en texto plano. La autenticación usa
tokens de inicio de sesión firmados (JWT) que caducan al cabo de una semana y dejan de
funcionar en cuanto cambias tu contraseña o activas un autenticador en otro dispositivo. Las imágenes subidas y los datos de la cuenta se
almacenan en servidores operados por Hetzner Online GmbH, en Alemania (UE). Usamos HTTPS para
cifrar los datos en tránsito.

Ningún método de almacenamiento o transmisión es 100 % seguro; no podemos garantizar una
seguridad absoluta, pero adoptamos medidas razonables para proteger tus datos, incluidos los
límites de peticiones, los bloqueos tras intentos de acceso por fuerza bruta y el bloqueo de
IP por tráfico abusivo. Si una violación de seguridad pone en riesgo tus datos, notificaremos
a la AEPD y, cuando sea necesario, a ti (artículos 33 y 34 del RGPD).

## Transferencias internacionales de datos

Los datos de tu cuenta y de tu biblioteca se almacenan en la UE. Cloudflare, Inc. es una
empresa estadounidense que opera una red global, por lo que tus peticiones pueden tratarse en
centros de datos fuera de la UE/EEE. Las transferencias a Cloudflare se basan en el Marco de
Privacidad de Datos UE-EE. UU., en el que Cloudflare está certificada (decisión de adecuación
de la Comisión Europea de 10 de julio de 2023, artículo 45 del RGPD), y en las Cláusulas
Contractuales Tipo de la Comisión Europea incluidas en el contrato de encargo del tratamiento
de Cloudflare (artículo 46 del RGPD). Puedes pedirnos más información sobre estas garantías en
privacy@renar.app.

## Cambios en esta política

Podemos actualizar esta política a medida que cambie la aplicación. Los cambios sustanciales se
indicarán con la fecha de «Última actualización» actualizada más arriba, y te los comunicaremos
en la aplicación o por correo electrónico antes de que entren en vigor.

## Contacto

Preguntas, solicitudes o reclamaciones sobre esta política o sobre tus datos:
privacy@renar.app.
