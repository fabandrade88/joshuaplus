import type { PhoneHelp } from "./types";

export const phoneHelpPtBR: PhoneHelp = {
  start: {
    title: "Primeiros passos",
    line: "Da sua música aos instrumentos",
    steps: [
      {
        iphone: "Toque em {phone.import} e escolha uma música sua no app Arquivos, deste aparelho ou do iCloud Drive.",
        android: "Toque em {phone.import} e escolha uma música sua, deste aparelho ou do Google Drive.",
      },
      "Toque na música para abrir e em ▶ para ouvir. O Joshua+ acha o andamento e põe um clique no tempo dela.",
      "Uma música aberta tem três abas no alto: {phone.mix.instruments}, {phone.practice.title} e {phone.record.title}. Embaixo, em qualquer aba, ▶ toca e ● grava.",
      "Em {phone.mix.instruments}, toque em {phone.separateAll} e cada instrumento ganha o seu próprio volume.",
      "Na primeira vez, o app pede para baixar o motor de separação. Depois ele funciona sem internet. Deixe o Joshua+ aberto enquanto ele separa.",
      "Use arquivos seus, como MP3, M4A, WAV ou FLAC. Músicas baixadas em serviços de streaming são protegidas e não abrem em outros apps.",
    ],
  },
  folders: {
    title: "Pastas de música",
    line: "A pasta inteira, sem copiar",
    steps: [
      {
        iphone: "Com {phone.catalog.add}, o Joshua+ mostra todas as músicas de uma pasta sua. Elas continuam onde estão.",
        android: "Com {phone.catalog.add}, o Joshua+ mostra todas as músicas de uma pasta sua. Elas continuam onde estão. A pasta Download em si não pode ser escolhida, mas uma pasta dentro dela pode.",
      },
      "Uma música só é copiada para o app quando você a abre ou separa. Assim, a pasta não ocupa espaço.",
      "Pôs músicas novas na pasta? Toque nesta seta, ao lado do nome da pasta, e elas aparecem.",
    ],
  },
  mix: {
    title: "Volumes e clique",
    line: "Toque no lugar de um instrumento",
    steps: [
      "Em {phone.mix.instruments}, arraste a barra de um instrumento para mudar o volume dele.",
      "O alto-falante silencia o instrumento, para você tocar no lugar dele. {phone.solo.only} deixa só ele tocando.",
      "{phone.pan.title}, abaixo dos instrumentos, põe cada um mais para um lado. {mix.reset} desfaz as mudanças de volume.",
      "O metrônomo fica logo abaixo dos instrumentos. A engrenagem dele abre o som do clique e a contagem antes de tocar.",
      "{phone.click.fix} Toque na engrenagem, abra essa linha e toque em {phone.click.tap} junto com a música, 4 vezes ou mais: o clique segue você.",
    ],
  },
  practice: {
    title: "Praticar",
    line: "Mais devagar, em outro tom",
    steps: [
      "Em {phone.practice.title}, arraste as barras de velocidade e de tom: a música toca mais devagar ou em outro tom. {phone.speed.reset} desfaz.",
      "Para repetir um trecho, toque em {phone.loop.title}. No {phone.bars.title}, toque onde o trecho começa e depois onde termina.",
      "Ligue {guide.chords} e eles aparecem acima do ▶ enquanto a música toca. Ligue {guide.lyrics} e toque em {guide.paste} para ler enquanto toca.",
      "O que está ligado aparece acima do ▶, em qualquer aba: outra velocidade, um trecho que se repete, {phone.solo.only}. Toque ali para desligar.",
    ],
  },
  record: {
    title: "Gravar",
    line: "Você tocando junto com a música",
    steps: [
      "Use fones, de preferência com fio. Com o alto-falante, o microfone grava a música também.",
      "Tem uma interface de áudio? Conecte-a e, em {phone.record.title}, toque em {phone.input.title} e escolha o canal: a barra dele se mexe quando você toca.",
      "Toque em ● para gravar junto com a música e em {phone.record.stop} para terminar. A nova gravação aparece em {phone.record.title}.",
      "A gravação fica guardada como você tocou. Ajuste aqui o volume dela e o da {phone.mix.song}. Para silenciar o que você toca, use o alto-falante em {phone.mix.instruments}.",
      "Logo abaixo fica a lista das gravações da música. Toque em uma para ouvir: a partir daí, é ela que toca com a música.",
      "Uma gravação soa atrasada ou adiantada? Toque em ⋯ ao lado dela e acerte em {phone.takes.timing}. Ali também dá para renomear ou apagar.",
    ],
  },
  video: {
    title: "Gravar com vídeo",
    line: "Um vídeo pronto para postar",
    steps: [
      "Toque na câmera, ao lado do ●, para se filmar tocando. O som vem do que você escolheu em {phone.record.title}, na linha {phone.input.title}.",
      "Depois, em {phone.record.title}, toque em {phone.video.make}: escolha o formato, ponha textos e corte o começo e o fim. Mais tarde, ele fica em ⋯ ao lado da gravação.",
      {
        iphone: "Toque em {phone.export.share} para postar ou salvar em Fotos. O vídeo também fica no app Arquivos, na pasta Exports do Joshua+.",
        android: "Toque em {phone.export.share} para postar, ou escolha ali “Salvar neste celular”. Faça isso logo: o app apaga o vídeo depois de um dia.",
      },
    ],
  },
  lists: {
    title: "Listas",
    line: "O seu repertório, na ordem certa",
    steps: [
      "Toque em {phone.lists.new} e adicione as músicas: um repertório, um ensaio, o que você estuda.",
      "Arraste uma música pelos três traços para mudar a ordem.",
      "Em {phone.lists.play}, a lista começa pela primeira música. Com {playlist.auto} ligado, a lista segue sozinha, mesmo com a tela bloqueada.",
    ],
  },
  export: {
    title: "Compartilhar áudio",
    line: "A sua mixagem fora do app",
    steps: [
      "Na música aberta, toque nesta seta no alto e depois em {phone.export.title}: o que você ouve, com a sua gravação, vira um arquivo só.",
      {
        iphone: "Compartilhe na hora ou pegue depois no app Arquivos, na pasta Exports do Joshua+.",
        android: "Compartilhe na hora, ou escolha ali “Salvar neste celular”: o app apaga o arquivo depois de um dia.",
      },
    ],
  },
  care: {
    title: "Dicas e problemas",
    line: "Permissões, interface, espaço",
    steps: [
      {
        iphone: "Não grava ou não filma? Abra os Ajustes do aparelho, escolha Joshua+ na lista de apps e ligue o microfone e a câmera.",
        android: "Não grava ou não filma? Nas configurações do aparelho, abra Apps, Joshua+ e Permissões, e permita o microfone e a câmera.",
      },
      "A sua interface não grava? Desconecte outros microfones USB, como o de uma webcam, conecte a interface de novo e escolha-a em {phone.record.title}, na linha {phone.input.title}.",
      "Para renomear uma música, pôr em uma lista ou excluir, abra a música e toque em ⋯ no alto.",
      "A biblioteca mostra quantas músicas podem ficar separadas. Este botão, também em ⋯, abre vaga para outra: só os instrumentos são apagados.",
      {
        iphone: "Se você apagar o app, as músicas e gravações vão junto. Antes, copie a pasta do Joshua+ para outro lugar no app Arquivos.",
        android: "Se você desinstalar o app, as músicas e gravações vão junto. Antes, exporte o que quiser guardar.",
      },
    ],
  },
};
