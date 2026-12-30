use eframe::egui;

use crate::ui::kit::section;

const TIPS: [(&str, &[&str]); 12] = [
    (
        "Janela",
        &[
            "Tab ou Só o campo: esconde os painéis; Tab ou Esc traz de volta.",
            "Barra de cima: arraste para mover a janela; dois cliques maximizam.",
            "Só o campo: arraste os botões da janela para movê-la.",
            "Bordas e cantos da janela: arraste para mudar o tamanho.",
            "Clique no título de um painel para recolher ou abrir.",
            "Arraste a borda abaixo das abas para mudar a altura.",
        ],
    ),
    (
        "Posar",
        &[
            "Poses prontas: um clique troca a pose inteira do manequim escolhido.",
            "Arraste mão ou pé para mover o membro.",
            "Arraste outra peça para girá-la.",
            "Arraste a pelve para mover o corpo.",
            "Anéis: giro preciso da peça selecionada.",
            "Ponto amarelo: direção do cotovelo ou joelho.",
            "De perto (F na mão ou no pé), dedos e ponta do pé também se movem.",
            "Ponta ou meio do dedo: dobra o dedo inteiro; base: abre e fecha.",
            "Roda durante o arrasto: aproxima ou afasta a peça da câmera.",
            "Esc: cancela o arrasto.",
        ],
    ),
    (
        "Vários manequins",
        &[
            "Clique num manequim para escolher qual posar.",
            "Disco no chão: arrasta o manequim escolhido pelo piso.",
            "Anel verde da pelve: vira o corpo inteiro.",
            "Ctrl+D: duplica. Delete: remove.",
        ],
    ),
    (
        "Objetos",
        &[
            "Objeto, na barra de cima: adiciona caixa, esfera, rampa e outras formas.",
            "Arraste o objeto para mover; a roda aproxima ou afasta da câmera.",
            "Quadrados coloridos: esticam um lado.",
            "Anéis: giram. Disco no chão: arrasta pelo piso.",
            "Aba Objeto: medidas em centímetros, cor e giros prontos.",
            "Prender à mão: o objeto acompanha o braço e as poses prontas.",
            "Objeto preso: arrastar move o braço; os anéis mudam o encaixe.",
            "Objeto preso encosta no corpo e no chão, sem atravessar.",
            "Duas mãos: arrastar a segunda mão a desliza pelo cabo.",
            "Ctrl+D: duplica. Delete: remove.",
        ],
    ),
    (
        "Notas",
        &[
            "Nota, na barra de cima, ou N: clique onde quer escrever.",
            "No corpo, num objeto ou no chão, a nota fica presa e se move e gira junto.",
            "No vazio, a nota fica solta no ar. Todas fazem parte da cena 3D.",
            "Enter termina; Shift+Enter pula linha; dois cliques editam de novo.",
            "Arraste o texto para mover; arraste a bolinha para trocar o ponto.",
            "Anéis giram a nota; rolar enquanto arrasta afasta ou aproxima.",
            "Aba Nota: virar para a câmera, tamanho, cor, contorno, prender e soltar. Delete: apaga.",
            "Aba Exportar, em Quadro: ligue ou desligue Notas na imagem.",
        ],
    ),
    (
        "Sol e sombras",
        &[
            "Sol, na barra de cima, ou L: mostra o sol na cena.",
            "Arraste a esfera: para os lados ela dá a volta; para cima, encurta a sombra.",
            "Atrás do manequim, a esfera aparece encoberta: a luz vem de trás.",
            "Ponto amarelo no chão: leva a ponta da sombra até onde você quiser.",
            "Aba Luz: horários prontos, força, borda difusa e sombras no chão ou no boneco.",
        ],
    ),
    (
        "Estilos",
        &[
            "Construção: corpo em branco, com eixos que acompanham a superfície.",
            "Atari: esboço-guia transparente, para desenhar por cima.",
            "Blocos: corpo em caixas, para entender planos, luz e perspectiva.",
        ],
    ),
    (
        "Linhas",
        &[
            "Aba Visual: espessura e cor de cada tipo de linha.",
            "Com mais de um manequim, cada um pode ter cores só dele.",
            "Encobertas: o quanto se vê das linhas que ficam atrás do corpo.",
        ],
    ),
    (
        "Imagem de referência",
        &[
            "Imagem, na barra de cima, abre um arquivo; Ctrl+V cola uma copiada.",
            "Ao lado: arraste para mover; roda ou cantos mudam o tamanho.",
            "Atrás ou Por cima: serve de guia para montar a pose.",
            "Destrave na aba Imagem para ajustar o lugar.",
            "No canto da imagem: – minimiza e a lixeira apaga; clique na miniatura para abrir.",
            "Nunca sai na imagem exportada nem é salva com a pose.",
        ],
    ),
    (
        "Câmera",
        &[
            "Fundo ou botão direito: gira.",
            "Espaço ou Shift + arrastar, ou botão do meio: desloca.",
            "Setas: sobe, desce e vai para os lados.",
            "Roda: zoom na direção do cursor.",
            "F: enquadra a peça selecionada.",
            "Teclas 1 a 4: frente, 3/4, perfil e costas.",
            "Tecla 0: volta ao começo e mostra todos.",
        ],
    ),
    (
        "Atalhos",
        &[
            "Ctrl+Z e Ctrl+Shift+Z: desfaz e refaz.",
            "M: espelha a pose.",
            "Ctrl+C: copia a imagem como na tela.",
            "Ctrl+S e Ctrl+O: salva e abre a pose.",
        ],
    ),
    (
        "Exportar",
        &[
            "Passe o mouse numa versão para vê-la na tela.",
            "Salvar gera um arquivo por versão marcada, com o mesmo enquadramento.",
            "Nome repetido ganha um número; nada é substituído.",
        ],
    ),
];

pub fn help(ui: &mut egui::Ui) {
    for (name, tips) in TIPS {
        section(ui, name, |ui| {
            for tip in tips {
                ui.label(*tip);
            }
        });
    }
}
