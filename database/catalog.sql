UPDATE instruments SET
    uses='明視野観察|試料の観察', specification='対物レンズ 4×・10×・40×・100×',
    aliases='生物顕微鏡|光学|けんびきょう|こうがくけんびきょう|顕微鏡で観察|microscope|brightfield|4倍|10倍|40倍|100倍'
WHERE code='MIC-01';
UPDATE instruments SET
    uses='遠心分離|試料の分離', specification='卓上型・温度制御付き',
    aliases='遠心|えんしんき|えんしんぶんり|冷却遠心|centrifuge|centrifugation|ローター'
WHERE code='CEN-02';
UPDATE instruments SET
    uses='成分分離|定量分析', specification='送液・分離・UV 検出',
    aliases='HPLC|液クロ|えきくろ|液体クロマトグラフィー|クロマトグラフィー|chromatography|成分分析'
WHERE code='HPL-03';
UPDATE instruments SET
    uses='吸光度測定|スペクトル測定', specification='紫外・可視域の吸光度測定',
    aliases='UV-Vis|UV/Vis|分光光度計|きゅうこうど|ぶんこうこうどけい|absorbance|spectrophotometer|吸収スペクトル'
WHERE code='SPC-04';
UPDATE instruments SET
    uses='温度サイクル|温度制御', specification='96ウェルプレート対応',
    aliases='PCR|ピーシーアール|サーマルサイクラ|thermal cycler|thermocycler|96穴|96well'
WHERE code='PCR-05';
UPDATE instruments SET
    uses='表面観察|高倍率観察', specification='電子光学系による試料表面観察',
    aliases='SEM|走査電顕|電顕|けんびきょう|でんしけんびきょう|electron microscope|scanning electron microscopy|表面を観察'
WHERE code='SEM-06';
