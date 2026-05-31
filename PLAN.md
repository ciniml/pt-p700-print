Brother PT-P700 の印刷処理の実装

* コマンドリファレンス https://download.brother.com/welcome/docp010145/cv_ptp700_jpn_raster_100.pdf
* 渡した画像データをドットバイドットで出力 (QRコードなどを限界解像度で出力できるように)
* Rustで実装
* Windows/Linuxクロスプラットフォーム対応