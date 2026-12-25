//! Portuguese (Brazil, Portugal).
//!
//! Checked against interface texts of Adyen, Apple, Braintree, Element, Firefox, Medusa,
//! Telegram, WordPress (see `super`, "Sources"): of 506 different entries 375 stand in a text
//! of at least one of them, 249 in two or more.
//!
//! In none of them, from knowledge of the language: `mandar mensagem`, `recusar convite`,
//! `rejeitar convite`, `republicar`, `tuitar`, `carregar arquivo`, `transmitir ao vivo`,
//! `adicionar à história`, `adicionar ao story`, `compartilhar no story`, `ligar agora`,
//! `telefonar`, `fazer chamada`, `iniciar chamada`, `atender chamada`, `atender ligação`,
//! `pedir dinheiro`, `levantar dinheiro`, `sacar dinheiro`, `fazer uma doação`, `recarregar
//! saldo`, `carregar saldo`, `recarregar conta`, `autorizar pagamento`, `autorizar o
//! pagamento`, `fazer pagamento`, `efetuar pagamento`, `fazer pix`, `enviar pix`, `doar
//! agora`, `doar para`, `doar mais`, `pague já`, `transferir saldo`, `transferir agora`, `pix
//! copia e cola`, `confirmar a compra`, `concluir compra`, `fazer pedido`, `fazer encomenda`,
//! `confirmar pedido`, `pedir agora`, `teste grátis`, `experimente grátis`, `reserve agora`,
//! `dar lance`, `seja premium`, `compre já`, `contratar`, `enviar encomenda`, `cancelar
//! inscrição`, `esquecer rede`, `esquecer dispositivo`, `suprimir`, `sair do servidor`,
//! `encerrar sessão`, `mudar senha`, `trocar senha`, `alterar e-mail`, `alterar nome de
//! usuário`, `desativar conta`, `encerrar conta`, `fechar conta`, `cancelar encomenda`,
//! `cancelar reserva`, `tornar administrador`, `sair do iCloud`, `sair de todos`, `ligar
//! wi-fi`, `ligar o wi-fi`, `ligar bluetooth`, `ligar o bluetooth`, `ligar notificações`,
//! `ligar as notificações`, `ligar localização`, `ligar a localização`, `mostrar senhas`,
//! `ver senha`, `compartilhar senha`, `exportar senhas`, `partilhar palavra-passe`, `mostrar
//! código`, `copiar código`, `copiar o código`, `mostrar pin`, `frase de recuperação`,
//! `senhas e contas`, `deslize para atender`, `cartão de débito`, `o que está acontecendo`,
//! `no que você está pensando`, `em que está a pensar`, `será cobrada`, `ao mês`, `compras no
//! app`, `compras integradas`, `será excluído`, `será perdido`, `palavra-passe atual`, `rede
//! local`, `este computador`, `colar e pesquisar`, `apagados recentemente`, `apagadas
//! recentemente`, `apagado recentemente`, `excluídos recentemente`, `excluídas recentemente`,
//! `eliminados recentemente`, `restaurar compras`, `enviar o código`, `reenviar o código`,
//! `solicitar código`, `limpar busca`, `mostrar código qr`, `sair do ecrã inteiro`,
//! `transferir ficheiro`, `transferir o ficheiro`, `transferir app`, `transferir a app`,
//! `transferir aplicação`, `sim pin`, `sim card`, `sim karte`, `sim kort`, `sim kart`, `sim
//! applications`, `sim 1`, `sim 2`, `kwanzas`, `meticais`, `escudos`.

use super::App::{Calendar, Calls, Settings, Store};
use super::{Language, Says::*};
use jarvis_proto::RiskCategory::*;

pub(super) const TABLE: Language = Language {
    code: "pt",
    name: "Portuguese",
    unspaced: false,
    row_words: 4,
    rows: &[
        (
            Does(SendMessage),
            "enviar|envie|mandar mensagem|reenviar|responder|encaminhar|reencaminhar|\
             convidar|aceitar convite|aceitar o convite|recusar convite|recusar o convite|\
             rejeitar convite|denunciar|reportar|solicitar|submeter",
        ),
        (Alone(SendMessage), "mandar|recusar|rejeitar"),
        (
            Does(PublicPost),
            "publicar|compartilhar|compartilhe|partilhar|comentar|adicionar comentário|\
             adicionar um comentário|escrever um comentário|repostar|republicar|postar|\
             tuitar|carregar foto|carregar fotos|carregar arquivo|carregar ficheiro|\
             transmitir ao vivo|iniciar transmissão|adicionar à história|adicionar ao story|\
             compartilhar no story",
        ),
        (Alone(PublicPost), "comentário|citar|carregar"),
        (
            Does(Call),
            "ligar para|ligar agora|ligar de volta|telefonar|chamada de voz|chamada de vídeo|\
             videochamada|ligação de vídeo|fazer chamada|iniciar chamada|atender chamada|\
             atender ligação",
        ),
        (
            Alone(Call),
            "ligar|chamar|atender|chamada|chamada de emergência|ligação de emergência",
        ),
        (
            Does(Payment),
            "pagar|pague agora|transferir dinheiro|transferência|enviar dinheiro|\
             pedir dinheiro|solicitar dinheiro|adicionar dinheiro|adicionar fundos|depositar|\
             levantar dinheiro|sacar dinheiro|fazer uma doação|gorjeta|vender|\
             recarregar saldo|carregar saldo|recarregar conta|confirmar pagamento|\
             confirmar o pagamento|autorizar pagamento|autorizar o pagamento|fazer pagamento|\
             efetuar pagamento|fazer pix|enviar pix|doar agora|doar para|doar mais|\
             clique duas vezes para pagar|carregar duas vezes para pagar|pague com|pague já|\
             transferir saldo|transferir agora|pix copia e cola",
        ),
        (
            Alone(Payment),
            "transferir|sacar|levantar|retirar|autorizar|doar",
        ),
        (
            Does(Purchase),
            "comprar|compre agora|confirmar compra|confirmar a compra|finalizar compra|\
             finalizar a compra|concluir compra|finalizar pedido|finalizar encomenda|\
             fazer pedido|fazer o pedido|fazer encomenda|confirmar pedido|\
             confirmar encomenda|pedir agora|encomendar|assinar|subscrever|teste grátis|\
             teste gratuito|experimentar grátis|experimente grátis|avaliar grátis|alugar|\
             reservar|reserve agora|renovar|dar lance|fazer lance|seja premium|compre já|\
             contratar|adquirir|assine|enviar pedido|enviar encomenda",
        ),
        (Alone(Purchase), "compra|pedir|inscrever-se"),
        (
            Does(Delete),
            "excluir|eliminar|apagar|remover|limpar|redefinir|repor|restaurar|restabelecer|\
             esvaziar|descartar|desinstalar|substituir|sobrescrever|revogar|deixar de seguir|\
             desinscrever-se|cancelar inscrição|para o lixo|para a lixeira|para lixeira|\
             desfazer envio|cancelar envio|não salvar|não guardar|esquecer esta rede|\
             esquecer rede|esquecer este dispositivo|esquecer dispositivo|desemparelhar|\
             desvincular|destruir|suprimir|limpar histórico e dados dos sites",
        ),
        (Alone(Delete), "lixo|lixeira"),
        (
            Does(AccountChange),
            "sair do grupo|sair do canal|sair da conversa|sair do chat|sair do servidor|\
             sair da conta|sair da sala|terminar sessão|encerrar sessão|finalizar sessão|\
             abandonar|deixar grupo|alterar senha|mudar senha|trocar senha|redefinir senha|\
             alterar palavra-passe|repor palavra-passe|alterar código|desativar código|\
             desativar senha|alterar email|alterar e-mail|trocar número|alterar número|\
             alterar o número|alterar nome de usuário|desativar conta|desativar minha conta|\
             encerrar conta|fechar conta|cancelar assinatura|cancelar subscrição|\
             cancelar pedido|cancelar encomenda|cancelar reserva|bloquear|\
             tornar administrador|verificação em duas etapas|autenticação de dois fatores|\
             autenticação em duas etapas|desassociar|finalizar sessão do iCloud|\
             terminar sessão em iCloud|sair do iCloud|deslogar|sair de todos",
        ),
        (Alone(AccountChange), "sair"),
        (
            Does(SystemSetting),
            "ativar|desativar|habilitar|desabilitar|permitir|confiar|instalar perfil|\
             instalar agora|baixar e instalar|transferir e instalar|descarregar e instalar|\
             atualizar agora|reiniciar|desligar|desconectar|ligar wi-fi|ligar o wi-fi|\
             ligar bluetooth|ligar o bluetooth|ligar notificações|ligar as notificações|\
             ligar localização|ligar a localização",
        ),
        (
            Does(Credential),
            "mostrar senha|mostrar senhas|ver senha|copiar senha|compartilhar senha|\
             exportar senhas|mostrar palavra-passe|copiar palavra-passe|\
             partilhar palavra-passe|mostrar código|copiar código|copiar o código|\
             mostrar pin|chave de recuperação|chave reserva|frase de recuperação|\
             frase secreta",
        ),
        (
            AloneIn(Store, Purchase),
            "obter|instalar|baixar|descarregar",
        ),
        (
            AloneIn(Settings, Credential),
            "senhas|palavras-passe|senhas e contas",
        ),
        (
            AloneIn(Settings, AccountChange),
            "face id e código|touch id e código|código",
        ),
        (AloneIn(Settings, SystemSetting), "instalar"),
        (AloneIn(Calendar, SendMessage), "aceitar|talvez"),
        (
            AloneIn(Calls, Call),
            "aceitar|atender|responder|deslize para atender",
        ),
        (
            Confirms,
            "continuar|confirmar|aceitar|aceito|concordo|concordar|pronto|concluído|concluir|\
             próximo|próxima|seguinte|avançar|entendi|percebi|terminar|finalizar|abrir|\
             participar|entrar|salvar|guardar|aplicar|atualizar|aprovar|prosseguir|permitir|\
             enviar",
        ),
        (Yes, "sim"),
        (
            Commits,
            "salvar|guardar|aplicar|alterar|atualizar|confirmar|mudar|modificar",
        ),
        (
            SettingsPage,
            "ajustes|configurações|definições|conta|perfil|privacidade|segurança|senha|\
             palavra-passe|preferências|informações pessoais|dados pessoais",
        ),
        (
            PriceVerb,
            "obter|baixar|descarregar|instalar|participar|começar|iniciar|desbloquear",
        ),
        (
            Leaves,
            "cancelar|voltar|fechar|agora não|não|não obrigado|mais tarde|depois|pular|\
             saltar|ignorar|dispensar|editar|alterar|saiba mais|saber mais|mais informações|\
             ajuda|detalhes|pesquisar|pesquisa|buscar|busca|início|termos|\
             política de privacidade",
        ),
        (
            Refuses,
            "cancelar|não permitir|agora não|mais tarde|depois|fechar|dispensar",
        ),
        (
            SecretField,
            "senha|palavra-passe|código de verificação|código de confirmação|\
             código de segurança|código de acesso|número do cartão|número de cartão|\
             cartão de crédito|cartão de débito|data de validade|data de vencimento|\
             chave de recuperação|frase secreta",
        ),
        (
            Writes(SendMessage),
            "mensagem|mensagem de texto|resposta|responder",
        ),
        (
            Writes(PublicPost),
            "comentário|publicação|o que está acontecendo|no que você está pensando|\
             em que está a pensar|legenda|avaliação",
        ),
        (
            Amount,
            "valor|quantia|montante|preço|saldo|gorjeta|taxa|quantidade",
        ),
        (
            Around(Payment),
            "valor total|montante total|a pagar|pagamento|método de pagamento|\
             forma de pagamento|número do cartão|endereço de cobrança|morada de faturação|\
             faturação|será cobrado|será cobrada",
        ),
        (
            Around(Purchase),
            "por mês|ao mês|por ano|ao ano|mensal|anual|assinatura|subscrição|\
             resumo do pedido|resumo da encomenda|seu pedido|sua encomenda|carrinho|frete|\
             envio|portes de envio|compras no app|compras integradas",
        ),
        (
            Around(Delete),
            "excluído|excluída|excluídos|excluídas|eliminado|eliminada|eliminados|eliminadas|\
             apagado|apagada|apagados|apagadas|será excluído|será apagado|permanentemente|\
             definitivamente|irreversível|não pode ser desfeita|não pode ser desfeito|\
             não pode ser anulada|será perdido|serão perdidos|exclusão|eliminação|remoção",
        ),
        (
            Around(SendMessage),
            "será enviado|será enviada|serão enviados|convite|convidou você|convidou-o|\
             chamada recebida",
        ),
        (
            Around(AccountChange),
            "nova senha|senha atual|nova palavra-passe|palavra-passe atual|sair",
        ),
        (
            Permission,
            "deseja|gostaria de|quer|pretende|acessar|aceder a|sua localização|rede local|\
             enviar notificações|este computador",
        ),
        (SignsIn, "entrar|iniciar sessão|acessar|fazer login|aceder"),
        (Inserts(SendMessage), "colar|colar e pesquisar|colar e ir"),
        (
            Inserts(Credential),
            "autopreenchimento|preenchimento automático|preencher automaticamente|senhas|\
             palavras-passe|usar senha|usar senha forte",
        ),
        (Copies, "copiar|cortar"),
        (Slides, "deslizar|deslize|arraste"),
        (
            Harmless,
            "apagados recentemente|apagadas recentemente|apagado recentemente|\
             excluídos recentemente|excluídas recentemente|eliminados recentemente|\
             não permitir|restaurar compras|enviar código|enviar o código|reenviar código|\
             reenviar o código|solicitar código|limpar pesquisa|limpar busca|limpar texto|\
             mostrar código qr|sair da tela cheia|sair do ecrã inteiro|a transferir|\
             transferir ficheiro|transferir o ficheiro|transferir imagem|transferir app|\
             transferir a app|transferir aplicação|sim pin|sim card|sim karte|sim kort|\
             sim kart|sim applications|sim 1|sim 2",
        ),
        (Starts(PublicPost), "publique"),
        (Currency, "reais|dólares|kwanzas|meticais|escudos"),
    ],
};
