export function isLikelyCjkFont(name: string): boolean {
  const lower = name.toLowerCase();
  return (
    /[\u4e00-\u9fff]/.test(name) ||
    /(yahei|simhei|simsun|kaiti|fangsong|dengxian|jhenghei|mingliu|pingfang|hiragino|source han|noto sans sc|noto serif sc|noto sans tc|noto sans cjk|noto serif cjk|heiti|songti|lxgw|harmonyos|alibaba|mi sans|misans|sarasa|wenquanyi|wqy|yu gothic|meiryo|malgun|cjk)/.test(
      lower,
    )
  );
}

export const CINEMA_COLOR_SWATCHES = [
  '#FFFFFF',
  '#E8ECF2',
  '#FFF4D2',
  '#FFE14D',
  '#FFB833',
  '#FF9200',
  '#7DD3FC',
  '#000000',
  '#0B0D12',
  '#1E293B',
];
