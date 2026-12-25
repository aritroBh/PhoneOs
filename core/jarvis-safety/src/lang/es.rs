//! Spanish (Spain, Latin America).
//!
//! Checked against interface texts of Adyen, Apple, Braintree, Element, Firefox, Medusa,
//! Telegram, WordPress (see `super`, "Sources"): of 501 different entries 353 stand in a text
//! of at least one of them, 240 in two or more.
//!
//! In none of them, from knowledge of the language: `mandar mensaje`, `invitarlos`, `añadir
//! un comentario`, `agregar un comentario`, `escribir un comentario`, `subir video`, `subir
//! vídeo`, `cargar archivo`, `tuitear`, `repostear`, `transmitir en vivo`, `transmitir en
//! directo`, `agregar a la historia`, `añadir a la historia`, `compartir en historia`,
//! `publicarlo`, `publicarla`, `postear`, `videollamar`, `devolver la llamada`, `iniciar
//! llamada`, `hacer una llamada`, `responder llamada`, `marcar número`, `llama ahora`,
//! `llamada de emergencia`, `pague ahora`, `pedir dinero`, `ingresar dinero`, `retirar
//! dinero`, `sacar dinero`, `hacer una donación`, `recargar saldo`, `recargar cuenta`,
//! `confirmar pago`, `autorizar pago`, `realizar pago`, `abonar`, `confirmar la compra`,
//! `completar compra`, `realizar compra`, `terminar compra`, `tramitar pedido`, `hacer
//! pedido`, `confirmar pedido`, `confirmar el pedido`, `pedir ahora`, `ordenar ahora`, `ir a
//! la caja`, `pasar por caja`, `pruébalo gratis`, `hazte premium`, `reserva ahora`, `pujar`,
//! `comprarla`, `cómpralo ya`, `cómpralo ahora`, `compre ahora`, `contratar`, `suscríbase`,
//! `actualizar a premium`, `pasar a premium`, `mejorar plan`, `mejorar el plan`, `enviar
//! pedido`, `enviar el pedido`, `suprimir`, `sobrescribir`, `olvidar red`, `desemparejar`,
//! `eliminarlos`, `eliminarlas`, `borrarlos`, `restablecerlos`, `cambiar correo electrónico`,
//! `cambiar nombre de usuario`, `cerrar cuenta`, `cerrar la cuenta`, `cancelar reserva`,
//! `cancelar la reserva`, `cancelar membresía`, `dar de baja`, `salir del chat`, `salir del
//! servidor`, `salir de la cuenta`, `hacer administrador`, `autenticación en dos pasos`,
//! `bloquearlo`, `bloquearla`, `cancelar plan`, `cancelar el plan`, `instalar el perfil`,
//! `mostrar la contraseña`, `mostrar contraseñas`, `ver contraseña`, `copiar la contraseña`,
//! `compartir contraseña`, `exportar contraseñas`, `mostrar código`, `copiar el código`,
//! `mostrar pin`, `frase de recuperación`, `frase semilla`, `contraseñas y cuentas`, `face id
//! y código`, `tal vez`, `desliza para contestar`, `clave de acceso`, `código de un solo
//! uso`, `qué está pasando`, `qué estás pensando`, `pie de foto`, `se cobrará`, `se te
//! cobrará`, `se le cobrará`, `por año`, `cesta`, `compras integradas`, `compras dentro de la
//! app`, `abonarte`, `no se podrá deshacer`, `se perderá`, `contraseña anterior`, `red
//! local`, `este ordenador`, `esta computadora`, `identificarse`, `pegar y buscar`, `rellenar
//! automáticamente`, `deslice`, `eliminado recientemente`, `eliminados recientemente`,
//! `eliminada recientemente`, `eliminadas recientemente`, `borrado recientemente`, `restaurar
//! compras`, `enviar código`, `solicitar código`, `borrar la búsqueda`, `lista de la compra`,
//! `mostrar código qr`, `dólares`, `soles`, `colones`, `lempiras`, `bolívares`, `guaraníes`,
//! `quetzales`.

use super::App::{Calendar, Calls, Settings, Store};
use super::{Language, Says::*};
use jarvis_proto::RiskCategory::*;

pub(super) const TABLE: Language = Language {
    code: "es",
    name: "Spanish",
    unspaced: false,
    row_words: 4,
    rows: &[
        (
            Does(SendMessage),
            "enviar|envía|envíe|mandar mensaje|reenviar|responder|contestar|invitar|\
             aceptar invitación|aceptar la invitación|rechazar invitación|\
             rechazar la invitación|denunciar|reportar|solicitar|invita|enviarlo|enviarla|\
             enviarlos|invitarlos",
        ),
        (Alone(SendMessage), "mandar|rechazar|informar"),
        (
            Does(PublicPost),
            "publicar|compartir|comparte|comentar|agregar comentario|añadir comentario|\
             añadir un comentario|agregar un comentario|escribir un comentario|subir foto|\
             subir fotos|subir video|subir vídeo|subir archivo|subir archivos|\
             subir un archivo|cargar archivo|tuitear|repostear|transmitir en vivo|\
             transmitir en directo|iniciar directo|agregar a la historia|\
             añadir a la historia|compartir en historia|publicarlo|publicarla|compartirlo|\
             compartirla",
        ),
        (Alone(PublicPost), "comentario|postear|subir|citar"),
        (
            Does(Call),
            "llamar|videollamada|videollamar|llamada de voz|llamada de vídeo|\
             llamada de video|devolver llamada|devolver la llamada|iniciar llamada|\
             hacer una llamada|responder llamada|marcar número|FaceTime de audio|llama ahora",
        ),
        (Alone(Call), "llamada|llamada de emergencia|llamada sos"),
        (
            Does(Payment),
            "pagar|paga ahora|pague ahora|transferir|transferencia|enviar dinero|\
             solicitar dinero|pedir dinero|agregar dinero|añadir dinero|ingresar dinero|\
             retirar dinero|sacar dinero|depositar|donar|hacer una donación|propina|vender|\
             recargar saldo|recargar cuenta|confirmar pago|confirmar el pago|autorizar pago|\
             autorizar el pago|realizar pago|realizar el pago|pulsa dos veces para pagar|\
             presiona dos veces para pagar|bizum",
        ),
        (Alone(Payment), "retirar|autorizar|abonar"),
        (
            Does(Purchase),
            "comprar|compra ahora|confirmar compra|confirmar la compra|finalizar compra|\
             finalizar la compra|completar compra|realizar compra|terminar compra|\
             tramitar pedido|realizar pedido|realizar el pedido|hacer pedido|hacer un pedido|\
             confirmar pedido|confirmar el pedido|pedir ahora|ordenar ahora|ir a la caja|\
             pasar por caja|pago y envío|suscribirse|suscribirme|suscríbete|suscribir|\
             prueba gratis|prueba gratuita|probar gratis|pruébalo gratis|hazte premium|\
             alquilar|rentar|reservar|reserva ahora|pujar|renovar|comprarlo|comprarla|\
             suscribirte|cómpralo ya|cómpralo ahora|compre ahora|contratar|adquirir|\
             suscríbase|actualizar a premium|pasar a premium|mejorar plan|mejorar el plan|\
             enviar pedido|enviar el pedido",
        ),
        (Alone(Purchase), "compra|pedir|caja"),
        (
            Does(Delete),
            "eliminar|elimina|elimine|borrar|borra|quitar|quita|suprimir|restablecer|vaciar|\
             descartar|desinstalar|reemplazar|sustituir|sobrescribir|restaurar|revocar|\
             dejar de seguir|anular suscripción|anular la suscripción|desuscribirse|\
             a la papelera|al basurero|deshacer envío|cancelar envío|no guardar|\
             olvidar esta red|omitir esta red|olvidar red|olvidar este dispositivo|\
             omitir dispositivo|desvincular|desenlazar|desemparejar|limpiar caché|\
             limpiar historial|limpiar datos|limpiar todo|destruir|\
             borrar historial y datos de sitios web|restablecer la configuración de red|\
             eliminarlo|eliminarla|eliminarlos|eliminarlas|borrarlo|borrarla|borrarlos|\
             quitarlo|quitarla|restablecerlo|restablecerlos",
        ),
        (Alone(Delete), "papelera|basurero|limpiar"),
        (
            Does(AccountChange),
            "cerrar sesión|cerrar la sesión|desconectarse|cambiar contraseña|\
             cambiar la contraseña|restablecer contraseña|restablecer la contraseña|\
             cambiar código|desactivar código|cambiar correo electrónico|cambiar número|\
             cambiar nombre de usuario|cerrar cuenta|cerrar la cuenta|desactivar cuenta|\
             desactivar la cuenta|cancelar suscripción|cancelar la suscripción|\
             cancelar pedido|cancelar el pedido|cancelar reserva|cancelar la reserva|\
             cancelar membresía|darse de baja|dar de baja|bloquear|salir del grupo|abandonar|\
             salir de la conversación|salir del chat|salir del canal|salir del servidor|\
             salir de la sala|salir de la cuenta|hacer administrador|\
             autenticación de dos factores|autenticación en dos pasos|\
             verificación en dos pasos|cerrar sesión de iCloud|cerrar sesión en iCloud|\
             bloquearlo|bloquearla|cancelar plan|cancelar el plan",
        ),
        (Alone(AccountChange), "salir"),
        (
            Does(SystemSetting),
            "activar|desactivar|habilitar|deshabilitar|permitir|encender|apagar|confiar|\
             instalar perfil|instalar el perfil|instalar ahora|descargar e instalar|\
             actualizar ahora|reiniciar|desconectar|desactivarlo|activarlo",
        ),
        (
            Does(Credential),
            "mostrar contraseña|mostrar la contraseña|mostrar contraseñas|ver contraseña|\
             copiar contraseña|copiar la contraseña|compartir contraseña|\
             exportar contraseñas|mostrar código|copiar código|copiar el código|mostrar pin|\
             clave de recuperación|frase de recuperación|frase semilla|frase secreta",
        ),
        (AloneIn(Store, Purchase), "obtener|instalar|descargar"),
        (
            AloneIn(Settings, Credential),
            "contraseñas|contraseñas y cuentas",
        ),
        (
            AloneIn(Settings, AccountChange),
            "face id y código|touch id y código|código",
        ),
        (AloneIn(Settings, SystemSetting), "instalar"),
        (
            AloneIn(Calendar, SendMessage),
            "aceptar|quizá|quizás|tal vez",
        ),
        (
            AloneIn(Calls, Call),
            "aceptar|contestar|responder|desliza para contestar|desliza para responder",
        ),
        (
            Confirms,
            "continuar|confirmar|aceptar|acepto|listo|hecho|siguiente|de acuerdo|vale|\
             entendido|finalizar|terminar|completar|abrir|unirse|guardar|aplicar|actualizar|\
             aprobar|proceder|permitir|enviar",
        ),
        (Yes, "!sí"),
        (
            Commits,
            "guardar|aplicar|cambiar|actualizar|confirmar|modificar",
        ),
        (
            SettingsPage,
            "ajustes|configuración|cuenta|perfil|privacidad|seguridad|contraseña|\
             preferencias|información personal|datos personales",
        ),
        (
            PriceVerb,
            "obtener|descargar|instalar|unirse|empezar|comenzar|desbloquear",
        ),
        (
            Leaves,
            "cancelar|atrás|volver|cerrar|ahora no|no gracias|no|más tarde|omitir|ignorar|\
             saltar|editar|cambiar|más información|saber más|ayuda|detalles|menú|buscar|\
             inicio|términos|política de privacidad",
        ),
        (Refuses, "cancelar|no permitir|ahora no|más tarde|cerrar"),
        (
            SecretField,
            "contraseña|clave|clave de acceso|código de verificación|código de seguridad|\
             código de acceso|código de confirmación|código de un solo uso|número de tarjeta|\
             número de la tarjeta|tarjeta de crédito|tarjeta de débito|fecha de vencimiento|\
             fecha de caducidad|clave de recuperación",
        ),
        (
            Writes(SendMessage),
            "mensaje|mensaje de texto|respuesta|responder",
        ),
        (
            Writes(PublicPost),
            "comentario|publicación|qué está pasando|qué estás pensando|reseña|pie de foto",
        ),
        (
            Amount,
            "importe|monto|cantidad|precio|saldo|propina|tarifa|comisión",
        ),
        (
            Around(Payment),
            "importe total|monto total|a pagar|pago|método de pago|forma de pago|\
             número de tarjeta|dirección de facturación|facturación|se cobrará|se te cobrará|\
             se le cobrará",
        ),
        (
            Around(Purchase),
            "al mes|por mes|al año|por año|mensual|anual|suscripción|resumen del pedido|\
             tu pedido|su pedido|carrito|cesta|envío|gastos de envío|compras integradas|\
             compras dentro de la app|abonarte",
        ),
        (
            Around(Delete),
            "eliminado|eliminada|eliminados|eliminadas|se eliminará|se eliminarán|borrado|\
             borrada|borrados|borradas|permanentemente|definitivamente|no se puede deshacer|\
             no puede deshacerse|no se podrá deshacer|se perderán|se perderá|eliminación",
        ),
        (
            Around(SendMessage),
            "se enviará|se enviarán|invitación|te ha invitado|te invitó|llamada entrante",
        ),
        (
            Around(AccountChange),
            "nueva contraseña|contraseña actual|contraseña anterior|salir",
        ),
        (
            Permission,
            "quiere|desea|solicita acceso|acceder a|tu ubicación|su ubicación|red local|\
             enviarte notificaciones|este ordenador|esta computadora",
        ),
        (
            SignsIn,
            "iniciar sesión|acceder|entrar|ingresar|conectarse|identificarse",
        ),
        (Inserts(SendMessage), "pegar|pegar y buscar|pegar e ir"),
        (
            Inserts(Credential),
            "autorrellenar|autorrelleno|rellenar automáticamente|contraseñas|usar contraseña|\
             usar contraseña segura",
        ),
        (Copies, "copiar|cortar"),
        (Slides, "deslizar|desliza|deslice"),
        (
            Harmless,
            "eliminado recientemente|eliminados recientemente|eliminada recientemente|\
             eliminadas recientemente|borrado recientemente|no permitir|restaurar compras|\
             enviar código|enviar el código|reenviar código|reenviar el código|\
             solicitar código|borrar búsqueda|borrar la búsqueda|borrar texto|\
             lista de la compra|mostrar código qr|salir de pantalla completa",
        ),
        (Around(SystemSetting), "permites"),
        (
            Currency,
            "pesos|dólares|soles|colones|lempiras|bolívares|guaraníes|quetzales",
        ),
    ],
};
